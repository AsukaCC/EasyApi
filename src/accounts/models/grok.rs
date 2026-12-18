//! Manual /models discovery shared by the Grok account editor and creation preview.
use super::registry;
use super::{
    ModelAccount, PrivateFields, Result, cache, crypto, discovery::Fetched, preview as editor,
};
use crate::{
    Store,
    accounts::connection_test::ProbeActor,
    accounts::{
        Error,
        grok_quota::{
            billing::{
                self,
                catalog::{self, Observation},
            },
            diagnostics,
        },
        header_overrides, oauth_response, probe_account,
        refresh::grok as oauth,
    },
    proxies::{self, ForwardProxy},
};
use axum::{
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::Response,
};
use chrono::{DateTime, Utc};
use reqwest::Url;
use serde_json::{Map, Value, json};
use sqlx::SqliteConnection;
use std::{
    collections::BTreeSet,
    time::{Duration, SystemTime},
};

const CHANGED: Error = Error::Bad("Model catalog changed during sync; reload the model list");
fn now() -> DateTime<Utc> {
    SystemTime::now().into()
}

struct Failure {
    code: &'static str,
    status: StatusCode,
    message: String,
}
impl Failure {
    fn config(message: &str) -> Self {
        Self {
            code: "configuration",
            status: StatusCode::BAD_REQUEST,
            message: message.into(),
        }
    }
    fn upstream(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            status: StatusCode::BAD_GATEWAY,
            message: message.into(),
        }
    }
    fn transport() -> Self {
        Self::upstream("transport", "Failed to request upstream model list")
    }
    fn reply(&self) -> Response {
        editor::failure(self.status, &self.message)
    }
}
struct Source {
    fields: PrivateFields,
    kind: String,
    proxy: Option<ForwardProxy>,
    url: Option<Url>,
    default: String,
}
impl Source {
    async fn load(db: &mut SqliteConnection, store: &Store, id: &str) -> Result<(Self, Vec<u8>)> {
        let row = ModelAccount::load(db, id).await?;
        if row.platform != "grok" {
            return Err(CHANGED);
        }
        let fields = crypto::open(&store.1, id, &row.envelope)?;
        let proxy = match row.proxy_id {
            Some(pid) => Some(ForwardProxy::load(db, &store.1, &pid).await?),
            None => None,
        };
        let default = crate::settings::grok::default_endpoint(db).await?;
        Ok((
            Self::new(store, row.kind, fields, proxy, default),
            row.envelope,
        ))
    }
    fn new(
        store: &Store,
        kind: String,
        fields: PrivateFields,
        proxy: Option<ForwardProxy>,
        default: &str,
    ) -> Self {
        let url = diagnostics::models_url(store, &kind, &fields.credentials, default);
        Self {
            fields,
            kind,
            proxy,
            url,
            default: default.into(),
        }
    }
    fn credential(&self, key: &str) -> &str {
        self.fields
            .credentials
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
    }
    fn proxy_version(&self) -> Option<(&str, &[u8])> {
        self.proxy
            .as_ref()
            .map(|p| (p.id.as_str(), p.tag.as_slice()))
    }
    async fn recheck(
        &self,
        db: &mut SqliteConnection,
        store: &Store,
        who: &ProbeActor,
        id: &str,
    ) -> Result<Self> {
        who.authorize(db, id).await?;
        let (current, _) = Self::load(db, store, id).await?;
        if current.kind != self.kind
            || current.url != self.url
            || current.proxy_version() != self.proxy_version()
            || current.fields.credentials != self.fields.credentials
        {
            return Err(CHANGED);
        }
        Ok(current)
    }
    fn request(&self) -> std::result::Result<(&Url, HeaderMap), Failure> {
        let key = match self.kind.as_str() {
            "oauth"
                if !self.credential("refresh_token").is_empty()
                    && oauth::expiry(&self.fields.credentials).is_some_and(|t| t > now())
                    && !self.credential("access_token").is_empty() =>
            {
                self.credential("access_token")
            }
            "oauth" => {
                return Err(Failure::upstream(
                    "transport",
                    "Failed to get Grok access token",
                ));
            }
            "apikey" | "upstream" if !self.credential("api_key").is_empty() => {
                self.credential("api_key")
            }
            "apikey" | "upstream" => return Err(Failure::config("No Grok API key is available")),
            _ => {
                return Err(Failure::config(&format!(
                    "Unsupported Grok account type for upstream model sync: {}",
                    self.kind
                )));
            }
        };
        let url = self
            .url
            .as_ref()
            .ok_or_else(|| Failure::config("Invalid Grok base URL"))?;
        let mut headers = HeaderMap::new();
        let mut bearer = HeaderValue::from_str(&format!("Bearer {key}"))
            .map_err(|_| Failure::config("Invalid Grok authorization"))?;
        bearer.set_sensitive(true);
        headers.insert(header::AUTHORIZATION, bearer);
        headers.insert(header::ACCEPT, HeaderValue::from_static("application/json"));
        if self.kind == "oauth" {
            headers.insert(
                header::USER_AGENT,
                HeaderValue::from_static(concat!("EasyApi/", env!("CARGO_PKG_VERSION"))),
            );
            if url.scheme() == "https"
                && url.host_str() == Some("cli-chat-proxy.grok.com")
                && url.port().is_none()
            {
                for (header, key) in [("x-userid", "sub"), ("x-email", "email")] {
                    if !self.credential(key).is_empty() {
                        let mut value = HeaderValue::from_str(self.credential(key))
                            .map_err(|_| Failure::config("Invalid Grok account identity"))?;
                        value.set_sensitive(true);
                        headers.insert(header, value);
                    }
                }
            }
        }
        headers.extend(header_overrides::effective(&self.fields.credentials));
        Ok((url, headers))
    }
    fn builder(&self) -> reqwest::ClientBuilder {
        let client = reqwest::Client::builder()
            .no_proxy()
            .retry(reqwest::retry::never())
            .redirect(reqwest::redirect::Policy::none());
        match &self.proxy {
            Some(proxy) => client.proxy(proxy.route.clone()),
            None => client,
        }
    }
    fn secret(&self, headers: &HeaderMap, value: &str) -> bool {
        probe_account::echoes_secret(
            &self.fields.credentials,
            self.url.as_ref(),
            self.proxy.as_ref(),
            headers,
            value,
        )
    }
    async fn fetch(
        &self,
        store: &Store,
        url: &Url,
        headers: &HeaderMap,
    ) -> std::result::Result<Fetched, Failure> {
        let client = super::check_destination(
            self.builder(),
            url,
            store.8.url_allowlist.allow_private_hosts,
        )
        .await
        .map_err(|_| Failure::config("Invalid Grok base URL"))?
        .build()
        .map_err(|_| Failure::transport())?;
        let response = client
            .get(url.clone())
            .headers(headers.clone())
            .send()
            .await
            .map_err(|_| Failure::transport())?;
        let status = response.status();
        let body = oauth_response::read_bytes(response, super::model_list_limit())
            .await
            .map_err(|err| match err {
                oauth_response::ReadError::TooLarge => {
                    Failure::upstream("too_large", "Upstream model list response is too large")
                }
                _ => Failure::upstream("transport", "Failed to read upstream model list"),
            })?;
        if matches!(status.as_u16(), 404 | 405) {
            let models: BTreeSet<_> =
                super::model_map(self.fields.credentials.get("model_mapping"))
                    .into_values()
                    .map(|v| v.trim().to_owned())
                    .filter(|v| {
                        !v.is_empty()
                            && !v.contains('*')
                            && !super::retired(v)
                            && !self.secret(headers, v)
                    })
                    .collect();
            if !models.is_empty() {
                return Ok(Fetched {
                    models,
                    configured: true,
                    body: Vec::new(),
                });
            }
        }
        if !status.is_success() {
            return Err(Failure::upstream(
                "http_error",
                format!(
                    "Upstream model list request failed with HTTP {}",
                    status.as_u16()
                ),
            ));
        }
        let invalid = || {
            Failure::upstream(
                "invalid_response",
                "Upstream model list response was not valid JSON",
            )
        };
        let value = serde_json::from_slice(&body).map_err(|_| invalid())?;
        let models =
            catalog::model_ids(&value, |s| self.secret(headers, s)).map_err(|code| match code {
                "empty_catalog" => Failure::upstream(code, "Upstream returned no supported models"),
                _ => invalid(),
            })?;
        Ok(Fetched {
            models,
            configured: false,
            body,
        })
    }
    async fn discover(
        &self,
        store: &Store,
    ) -> (
        Option<&Url>,
        std::result::Result<(Fetched, HeaderMap), Failure>,
    ) {
        let (url, headers) = match self.request() {
            Ok(request) => request,
            Err(e) => return (None, Err(e)),
        };
        let result =
            tokio::time::timeout(Duration::from_secs(20), self.fetch(store, url, &headers))
                .await
                .unwrap_or_else(|_| Err(Failure::transport()));
        (Some(url), result.map(|found| (found, headers)))
    }
    async fn enrich(
        &self,
        found: &Fetched,
        headers: &HeaderMap,
        persist: bool,
        store: &Store,
    ) -> (Value, Map<String, Value>, &'static str) {
        let mut metadata = editor::metadata(&found.body, true);
        metadata.retain(|id, v| found.models.contains(id) && !self.secret(headers, &v.to_string()));
        let initial = editor::catalog_with_metadata(found, &self.fields, persist, metadata);
        let (mut result, caps, source) = registry::Lookup {
            base: self.url.as_ref(),
            proxy: self.proxy.as_ref(),
            headers,
        }
        .supplement(store, found, &self.fields, persist, initial)
        .await;
        if found.configured {
            result["discovery_source"] = "configured_fallback".into();
            let mut warnings = result["warnings"].as_array().cloned().unwrap_or_default();
            warnings.insert(0,json!({"code":"grok_model_catalog_configured_fallback","message":"The upstream model list was unavailable; configured IDs were used only for capability enrichment."}));
            result["warnings"] = warnings.into();
        } else {
            result["discovery_source"] = "upstream".into();
        }
        (result, caps, source)
    }
}

pub(super) async fn preview(store: &Store, kind: &str, fields: PrivateFields) -> Result<Response> {
    let source = Source::new(store, kind.into(), fields, None, "https://api.x.ai/v1");
    let (_, fetched) = source.discover(store).await;
    let result = match fetched {
        Ok((found, headers)) => {
            proxies::success(source.enrich(&found, &headers, false, store).await.0)
        }
        Err(e) => e.reply(),
    };
    Ok(result)
}

pub(super) async fn sync(store: &Store, who: &ProbeActor, id: &str) -> Result<Response> {
    let started = now();
    let mut tx = store.0.begin().await?;
    who.authorize(&mut tx, id).await?;
    let (mut source, envelope) = Source::load(&mut tx, store, id).await?;
    let active: bool =
        sqlx::query_scalar("SELECT status='active' FROM upstream_account_data WHERE account_id=?")
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
    tx.commit().await?;
    let mut refresh_failed = false;
    if active
        && source.kind == "oauth"
        && oauth::due(id, &source.fields.credentials, started.timestamp())
    {
        if oauth::for_probe(store, who, id, &envelope).await.is_ok() {
            let mut tx = store.0.begin().await?;
            who.authorize(&mut tx, id).await?;
            (source, _) = Source::load(&mut tx, store, id).await?;
            tx.commit().await?;
        } else {
            refresh_failed = true;
        }
    }
    let (url, fetched) = if refresh_failed {
        (
            None,
            Err(Failure::upstream(
                "transport",
                "Failed to get Grok access token",
            )),
        )
    } else {
        source.discover(store).await
    };
    let finished = now();
    let scope = url.map(|url| diagnostics::scope(id, &source.kind, url));
    let observation = match &fetched {
        Ok((f, _)) if f.configured => Observation::Fallback,
        Ok((f, _)) => Observation::Success(&f.models),
        Err(e) => Observation::Failure(e.code),
    };
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let mut current = source.recheck(&mut tx, store, who, id).await?;
    let changed = observation.merge(&mut current.fields, started, finished, scope.as_ref());
    if changed {
        if let Err(e) = billing::save_fields(store, &mut tx, id, &current.fields).await {
            return match fetched {
                Err(upstream) => Ok(upstream.reply()),
                Ok(_) => Err(e),
            };
        }
    }
    tx.commit().await?;
    let (found, headers) = match fetched {
        Ok(found) => found,
        Err(e) => return Ok(e.reply()),
    };
    let expected = current
        .fields
        .extra
        .as_ref()
        .and_then(|m| m.get(catalog::KEY))
        .ok_or(Error::Storage)?;
    if !changed || (!found.configured && expected["success_started_at"] != json!(started)) {
        return Err(CHANGED);
    }
    let (mut result, caps, metadata_source) = current.enrich(&found, &headers, true, store).await;
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let mut latest = source.recheck(&mut tx, store, who, id).await?;
    let extra = latest.fields.extra.get_or_insert_with(Default::default);
    if extra.get(catalog::KEY) != Some(expected) {
        return Err(CHANGED);
    }
    let hash = cache::config_hash("grok", &source.kind, &source.fields.credentials)
        .ok_or(Error::Storage)?;
    let saved = now();
    let mut snapshot = json!({"config_hash":hash,"synced_at":saved,"catalog":result});
    if found.configured {
        snapshot["configured"] = true.into();
        snapshot["mapping"] = json!(found.models);
    }
    extra.insert("upstream_model_catalog".into(), snapshot);
    if !caps.is_empty() {
        extra.insert("upstream_model_metadata".into(),json!({"models":caps,"source":metadata_source,"synced_at":saved.to_rfc3339_opts(chrono::SecondsFormat::Secs,true)}));
    }
    billing::save_fields(store, &mut tx, id, &latest.fields).await?;
    result["grok_model_diagnostics"] =
        diagnostics::view(store, id, &latest.kind, &latest.fields, &latest.default);
    tx.commit().await?;
    Ok(proxies::success(result))
}
