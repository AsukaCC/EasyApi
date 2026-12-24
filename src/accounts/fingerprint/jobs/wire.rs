//! Probe transports use the selected catalog model and collect provider-reported usage.
mod stream;
use super::state::Account;
use crate::{
    Store,
    accounts::{
        connection_test::{bedrock, claude, openai},
        crypto, dispatch,
        dto::Object,
        header_overrides, model_names, models, probe_account, quota, vertex,
    },
    personal_keys::gateway::fingerprint::NativeModel,
    proxies::ForwardProxy,
};
use axum::http::{HeaderMap, HeaderValue, header};
use reqwest::Url;
use serde_json::{Map, Value, json};
use sqlx::SqliteConnection;
pub(super) use stream::{Health, Progress};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Protocol {
    Chat,
    Anthropic,
    ClaudeOAuth,
    Bedrock,
    Vertex,
    Codex,
}
impl Protocol {
    fn claude_stream(self) -> bool {
        matches!(self, Self::ClaudeOAuth | Self::Vertex)
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::ClaudeOAuth | Self::Bedrock | Self::Vertex | Self::Codex => "native",
            Self::Chat => "chat",
            Self::Anthropic => "anthropic",
        }
    }
    pub fn endpoint(self) -> Option<&'static str> {
        match self {
            Self::Chat => Some("/v1/chat/completions"),
            Self::Anthropic => Some("/v1/messages"),
            Self::ClaudeOAuth | Self::Bedrock | Self::Vertex | Self::Codex => None,
        }
    }
    pub fn other(self) -> Self {
        match self {
            Self::Chat => Self::Anthropic,
            Self::Anthropic => Self::Chat,
            Self::ClaudeOAuth | Self::Bedrock | Self::Vertex | Self::Codex => self,
        }
    }
    pub fn turn(self, role: &str, text: &str) -> Value {
        if self == Self::Codex {
            let kind = if role == "assistant" {
                "output_text"
            } else {
                "input_text"
            };
            json!({"role":role,"content":[{"type":kind,"text":text}]})
        } else {
            json!({"role":role,"content":text})
        }
    }
    pub fn payload(
        self,
        model: &str,
        prompt: &str,
        effort: &str,
        session_metadata: Option<&Value>,
    ) -> Option<(Map<String, Value>, Option<u64>)> {
        if self.claude_stream() {
            let mut body = if self == Self::Vertex {
                claude::payload(None).ok()?
            } else {
                json!({"model":model,"stream":true})
            };
            let fields = body.as_object_mut()?;
            fields.remove("temperature");
            fields.insert("messages".into(), json!([self.turn("user", prompt)]));
            fields.insert("max_tokens".into(), 1536.into());
            if self == Self::Vertex
                && let Some(metadata) = session_metadata
            {
                fields.insert("metadata".into(), metadata.clone());
            }
            let family = if self == Self::Vertex {
                model.split_once('@').map_or(model, |(base, _)| base)
            } else {
                model
            };
            if !effort.is_empty()
                && !model_names::claude_levels(crate::accounts::claude_effort_id(family)).is_empty()
            {
                fields.insert("output_config".into(), json!({"effort": effort}));
            }
            return Some((std::mem::take(fields), Some(1536)));
        }
        if self == Self::Codex {
            let model = model_names::codex_model(model);
            let mut body = openai::codex_payload(model, prompt);
            if !effort.is_empty()
                && (["gpt-5", "gpt-6", "o1", "o3", "o4"]
                    .iter()
                    .any(|prefix| model.starts_with(prefix))
                    || model_names::grok_efforts(model))
            {
                body["reasoning"] = json!({"effort":effort});
            }
            return Some((std::mem::take(body.as_object_mut()?), None));
        }
        if self == Self::Bedrock {
            let mut body = json!({"anthropic_version":"bedrock-2023-05-31","messages":[{"role":"user","content":prompt}],"max_tokens":1536});
            if !effort.is_empty()
                && !model_names::claude_levels(crate::accounts::claude_effort_id(model)).is_empty()
            {
                body["output_config"] = json!({"effort":effort});
            }
            return Some((std::mem::take(body.as_object_mut()?), Some(1536)));
        }
        let limit = if matches!(effort, "" | "low" | "minimal" | "none") {
            4096
        } else {
            16384
        };
        let mut payload =
            json!({"model":model,"stream":false,"messages":[{"role":"user","content":prompt}]});
        let reasoning = ["gpt-5", "gpt-6", "o1", "o3", "o4"]
            .iter()
            .any(|s| model.starts_with(s));
        payload[if self == Self::Chat && reasoning {
            "max_completion_tokens"
        } else {
            "max_tokens"
        }] = json!(limit);
        if !effort.is_empty() {
            if self == Self::Chat {
                payload["reasoning_effort"] = effort.into();
            } else {
                payload["output_config"] = json!({"effort":effort});
                if !model_names::claude_levels(crate::accounts::claude_effort_id(model)).is_empty()
                    && !model.contains("opus-4-5")
                {
                    payload["thinking"] = json!({"type":"adaptive"});
                }
            }
        }
        Some((std::mem::take(payload.as_object_mut()?), Some(limit)))
    }
}

pub(super) struct Target {
    protocol: Protocol,
    vertex: Option<vertex::ServiceTarget>,
    url: Url,
    proxy: Option<ForwardProxy>,
    headers: HeaderMap,
    credentials: Object,
    pub native_model: Option<NativeModel>,
    pub meter_account: bool,
}
impl Target {
    pub async fn load(
        store: &Store,
        db: &mut SqliteConnection,
        account: &Account,
        account_id: &str,
        protocol: Protocol,
        model: &str,
    ) -> Option<Self> {
        let parent;
        let credentials = if protocol == Protocol::Codex
            && let Some(owner) = account.parent()
        {
            let cipher: Vec<u8> = sqlx::query_scalar("SELECT d.envelope FROM openai_shadow_credentials sc JOIN upstream_account_data d ON d.account_id=sc.owner_id WHERE sc.account_id=? AND sc.owner_id=? AND sc.owner_tag=?")
                .bind(account_id).bind(owner).bind(account.parent_tag()?).fetch_one(&mut *db).await.ok()?;
            parent = crypto::open(&store.1, owner, &cipher).ok()?;
            &parent.credentials
        } else {
            account.credentials()?
        };
        if account
            .extra()
            .is_some_and(|m| m.get("synthetic_ui_test") == Some(&Value::Bool(true)))
        {
            return None;
        }
        let mut service = None;
        let (url, headers, native_model) = if protocol == Protocol::Vertex {
            let fields = account.private_fields()?;
            let resolved = claude::vertex_model(model);
            let target =
                vertex::ServiceTarget::new(vertex::Publisher::Anthropic, &fields, &resolved)
                    .ok()?;
            let url = target.url.clone();
            service = Some(target);
            let mut headers = HeaderMap::new();
            headers.insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/json"),
            );
            (url, headers, Some(NativeModel::Vertex(resolved)))
        } else if protocol == Protocol::Bedrock {
            let (resolved, url) = bedrock::destination(credentials, model).ok()?;
            let mut headers = HeaderMap::new();
            headers.insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/json"),
            );
            (url, headers, Some(NativeModel::Bedrock(resolved)))
        } else if protocol == Protocol::ClaudeOAuth {
            let (url, headers) = claude::oauth_endpoint(credentials).ok()?;
            (url, headers, Some(NativeModel::Anthropic(model.to_owned())))
        } else if protocol == Protocol::Codex {
            let headers = openai::oauth_headers(account_id, credentials, false).ok()?;
            (
                Url::parse(openai::CODEX_RESPONSES).ok()?,
                headers,
                Some(NativeModel::Codex(
                    openai::forwarded_model(account.credentials()?, model)
                        .unwrap_or_else(|| model.to_owned()),
                )),
            )
        } else {
            let (url, headers) = Self::api_endpoint(store, account, protocol, credentials)?;
            (url, headers, None)
        };
        let proxy = match account.proxy() {
            Some(id) => Some(ForwardProxy::load(db, &store.1, id).await.ok()?),
            None => None,
        };
        let target = Self {
            protocol,
            vertex: service,
            native_model,
            url,
            headers,
            proxy,
            credentials: credentials.clone(),
            meter_account: quota::eligibility(account.extra(), super::now())?,
        };
        (target.safe_model(model)
            && target
                .native_model
                .as_ref()
                .is_none_or(|name| target.safe_model(name.id())))
        .then_some(target)
    }
    fn api_endpoint(
        store: &Store,
        account: &Account,
        protocol: Protocol,
        credentials: &Object,
    ) -> Option<(Url, HeaderMap)> {
        let key = credentials.get("api_key")?.as_str()?.trim();
        if key.is_empty() {
            return None;
        }
        let raw = credentials
            .get("base_url")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(if account.platform() == "anthropic" {
                "https://api.anthropic.com"
            } else {
                "https://api.openai.com"
            });
        let base = store.8.url_allowlist.validated_base(raw)?;
        let url = models::openai_endpoint(base, protocol.endpoint()?.strip_prefix("/v1")?);
        let mut headers = HeaderMap::new();
        headers.insert(header::ACCEPT, HeaderValue::from_static("application/json"));
        headers.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );
        if protocol == Protocol::Anthropic {
            headers.insert("anthropic-version", HeaderValue::from_static("2023-06-01"));
        }
        let scheme = account
            .extra()
            .and_then(|m| m.get("anthropic_apikey_auth_scheme"))
            .and_then(Value::as_str);
        let (name, mut v) = if protocol == Protocol::Chat || dispatch::uses_bearer(raw, scheme) {
            (
                "authorization",
                HeaderValue::from_str(&format!("Bearer {key}")).ok()?,
            )
        } else {
            ("x-api-key", HeaderValue::from_str(key).ok()?)
        };
        v.set_sensitive(true);
        headers.insert(name, v);
        headers.extend(header_overrides::effective(credentials));
        Some((url, headers))
    }
    fn safe_model(&self, s: &str) -> bool {
        !self
            .vertex
            .as_ref()
            .is_some_and(|target| target.echoes_key(s))
            && !(self.protocol == Protocol::Bedrock
                && bedrock::echoes_credentials(&self.credentials, s))
            && !probe_account::echoes_secret(
                &self.credentials,
                Some(&self.url),
                self.proxy.as_ref(),
                &self.headers,
                s,
            )
    }
    pub async fn send(
        mut self,
        store: &Store,
        id: &str,
        body: String,
        progress: &mut Progress,
    ) -> Result<String, Failure> {
        if let Some(target) = &self.vertex {
            let bearer = target
                .bearer(store, id, &self.credentials, self.proxy.as_ref())
                .await
                .map_err(|_| Failure::Upstream)?;
            self.headers.insert(header::AUTHORIZATION, bearer);
        }
        if self.protocol == Protocol::Bedrock
            && bedrock::authorize(
                &self.credentials,
                &self.url,
                &body,
                std::time::SystemTime::now(),
                &mut self.headers,
            )
            .is_err()
        {
            return Err(Failure::Upstream);
        }
        let mut builder = reqwest::Client::builder()
            .no_proxy()
            .retry(reqwest::retry::never())
            .redirect(reqwest::redirect::Policy::none());
        if let Some(proxy) = &self.proxy {
            builder = builder.proxy(proxy.route.clone());
        }
        let Ok(builder) = models::check_destination(
            builder,
            &self.url,
            store.8.url_allowlist.allow_private_hosts,
        )
        .await
        else {
            return Err(Failure::Fatal);
        };
        let client = if self.protocol == Protocol::Codex {
            store.8.openai_http2.client(
                builder,
                true,
                self.proxy.as_ref().and_then(|p| p.http_proxy_key),
            )
        } else {
            builder
                .build()
                .map(|client| crate::gemini_config::Transport::new(client, None))
        }
        .map_err(|_| Failure::Fatal)?;
        let request = client
            .client
            .post(self.url.clone())
            .headers(self.headers.clone())
            .body(body);
        let response = client
            .send(store, request)
            .await
            .map_err(Failure::transport)?;
        let status = response.status().as_u16();
        if self.protocol == Protocol::Codex {
            progress.health.headers(status, response.headers());
        } else if self.protocol.claude_stream() {
            progress.health.unauthorized = status == 403;
        }
        if status == 200
            && matches!(
                self.protocol,
                Protocol::Vertex | Protocol::ClaudeOAuth | Protocol::Codex
            )
        {
            return progress.read(response, |s| self.safe_model(s)).await;
        }
        let failure = match status {
            200 => None,
            408 | 504 => Some(Failure::Timeout),
            _ if matches!(
                self.protocol,
                Protocol::Bedrock | Protocol::Vertex | Protocol::ClaudeOAuth | Protocol::Codex
            ) =>
            {
                Some(Failure::Upstream)
            }
            400 | 404 | 405 | 422 => Some(Failure::Format),
            401 | 403 | 429 => Some(Failure::Fatal),
            _ => Some(Failure::Upstream),
        };
        let doc = crate::accounts::bounded_json::<Value>(response)
            .await
            .map_err(|_| failure.unwrap_or(Failure::Upstream))?;
        progress.observe(&doc, |s| self.safe_model(s));
        if self.protocol == Protocol::Codex && status == 429 {
            progress.health.body(&doc, |s| self.safe_model(s));
        }
        if let Some(error) = failure {
            return Err(error);
        }
        let text = self.protocol.text(&doc)?;
        if !self.safe_model(&text) {
            return Err(Failure::Fatal);
        }
        if self.protocol == Protocol::Bedrock && !text.is_empty() {
            progress.first();
        }
        Ok(text)
    }
}
impl Protocol {
    fn text(self, doc: &Value) -> Result<String, Failure> {
        if self == Self::Bedrock {
            return bedrock::preview(doc)
                .ok()
                .filter(|s| s.len() <= 16 << 10)
                .map(str::to_owned)
                .ok_or(Failure::Upstream);
        }
        let content = if self == Self::Chat {
            let choice = doc["choices"]
                .as_array()
                .and_then(|v| v.first())
                .ok_or(Failure::Upstream)?;
            if matches!(
                choice["finish_reason"].as_str(),
                Some("length" | "content_filter")
            ) {
                return Err(Failure::Upstream);
            }
            &choice["message"]["content"]
        } else {
            if matches!(doc["stop_reason"].as_str(), Some("max_tokens" | "refusal")) {
                return Err(Failure::Upstream);
            }
            &doc["content"]
        };
        let text = if let Some(s) = content.as_str().filter(|_| self == Self::Chat) {
            s.to_owned()
        } else {
            content
                .as_array()
                .into_iter()
                .flatten()
                .filter(|b| b["type"] == "text")
                .filter_map(|b| b["text"].as_str())
                .collect()
        };
        if text.len() > 16 << 10 {
            Err(Failure::Upstream)
        } else {
            Ok(text)
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Failure {
    Upstream,
    Format,
    Fatal,
    Timeout,
    Cancelled,
}

impl Failure {
    fn transport(error: reqwest::Error) -> Self {
        if error.is_timeout() {
            Self::Timeout
        } else {
            Self::Upstream
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn oauth_accounts_prepare_native_samples_from_the_saved_catalog_id() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::open(&directory.path().join("fingerprint.sqlite"))
            .await
            .unwrap();
        let model = "claude-sonnet-4-6";
        let mut db = store.0.begin().await.unwrap();
        for kind in ["oauth", "setup-token"] {
            let id = uuid::Uuid::now_v7().to_string();
            let fields = json!({"credentials":{"access_token":"fixture-only","api_key":"unused-fixture",
                "base_url":"https://fixture.invalid","model_mapping":{"claude-sonnet-4-6":"other"}}});
            let blob = crypto::seal_bytes(&store.1, &id, &serde_json::to_vec(&fields).unwrap())
                .ok()
                .unwrap();
            sqlx::query("INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES(?,'fixture','anthropic',?)")
                .bind(&id).bind(kind).execute(&mut *db).await.unwrap();
            sqlx::query("INSERT INTO upstream_account_data(account_id,envelope,credential_tag,batch_id,row_index,concurrency,priority,rate_units,auto_pause)
                VALUES(?1,?2,randomblob(32),?1,0,1,1,10000,1)").bind(&id).bind(blob).execute(&mut *db).await.unwrap();
            assert!(matches!(
                Account::load(&mut db, &store, &id, super::super::now()).await,
                Err(crate::accounts::Error::AccountNotFound)
            ));
            crate::accounts::historical_fixture(&mut db).await;
            let account = Account::load(&mut db, &store, &id, super::super::now())
                .await
                .ok()
                .unwrap();
            assert!(account.can_sample());
            let protocol = account.native_protocol().unwrap();
            assert!(protocol == Protocol::ClaudeOAuth);
            assert_eq!(protocol.name(), "native");
            assert!(protocol.endpoint().is_none());
            let target = Target::load(&store, &mut db, &account, &id, protocol, model)
                .await
                .unwrap();
            assert_eq!(
                target.url.as_str(),
                "https://api.anthropic.com/v1/messages?beta=true"
            );
            assert_eq!(target.native_model.as_ref().unwrap().id(), model);
            assert!(!target.headers.contains_key("x-api-key"));
            assert!(target.headers[header::AUTHORIZATION].is_sensitive());
            assert!(!target.safe_model("fixture-only"));
            sqlx::query("DROP VIEW temp.managed_upstream_accounts")
                .execute(&mut *db)
                .await
                .unwrap();
        }
    }
}
