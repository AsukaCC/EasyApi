//! The account test modal consumes a POST response as a stream of data-only SSE events.
pub(super) mod bedrock;
pub(super) mod claude;
mod compact;
mod gemini;
mod gemini_token;
pub(super) use gemini_token::prepare_catalog as prepare_gemini_catalog;
mod grok;
pub(super) use grok::{
    api_key_endpoint as grok_api_key_endpoint, media_endpoint as grok_media_endpoint,
    responses_endpoint as grok_responses_endpoint,
};
mod image;
mod oauth_image;
pub(super) mod openai;
mod repo;
mod text;
mod typesafe;
use super::{Result, account_id, crypto, dispatch, header_overrides, models};
use crate::{Store, proxies};
use axum::{
    body::{Body, Bytes},
    extract::{Path, State},
    http::{HeaderMap, header},
    response::{IntoResponse, Response},
};
use futures_util::{Stream, StreamExt, stream};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{convert::Infallible, time::Duration};
pub(crate) use typesafe::endpoint as typesafe_endpoint;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Grok(grok::Kind),
    Bedrock,
    Claude,
    Compact,
    Responses,
    Chat,
    Image,
    OAuthImage(oauth_image::Transport),
    Gemini,
    TypeSafe,
}

pub(super) fn oauth_usage_payload() -> Value {
    let mut payload = text::payload(Mode::Responses, "codex-auto-review", "hi");
    payload["store"] = false.into();
    payload
}

struct ProbeRequest {
    mode: Mode,
    model: String,
    url: reqwest::Url,
    headers: HeaderMap,
    payload: Value,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Input {
    model_id: String,
    mode: String,
    prompt: String,
    image_data_url: String,
    audio_data_url: String,
    reasoning_effort: Value,
}

fn mapped_model(fields: &super::dto::PrivateFields, requested: &str) -> Option<String> {
    let mapping = models::model_map(fields.credentials.get("model_mapping"));
    dispatch::mapped(&mapping, requested)
        .or_else(|| dispatch::mapped(&mapping, requested.trim()))
        .map(str::to_owned)
}

fn events(stream: impl Stream<Item = Value> + Send + 'static) -> Response {
    let body =
        Body::from_stream(stream.map(|event| Ok::<_, Infallible>(format!("data: {event}\n\n"))));
    (
        [
            ("content-type", "text/event-stream"),
            ("cache-control", "no-cache"),
            ("x-accel-buffering", "no"),
        ],
        body,
    )
        .into_response()
}
fn error(message: &str) -> Value {
    json!({"type":"error","error":message})
}
fn failed(message: &str) -> Response {
    events(stream::iter([error(message)]))
}

#[derive(Clone)]
pub(super) enum ProbeActor {
    Admin(super::FullAdmin),
    ScopedRefresh(crate::auth::scoped::KeyCredential),
    ModelSync(crate::auth::scoped::AdminCredential),
    Scheduled(super::scheduled_tests::Claim),
}
impl ProbeActor {
    pub(super) async fn authorize(
        &self,
        db: &mut sqlx::SqliteConnection,
        account_id: &str,
    ) -> Result<()> {
        match self {
            Self::Admin(admin) => admin.authorize_write(db).await,
            Self::ScopedRefresh(key) => {
                let (owner, policy) = key
                    .verified_policy(db)
                    .await
                    .map_err(super::Error::Authorization)?;
                proxies::require_acknowledgement(db, &owner).await?;
                super::edit::scoped::authorize_action(db, account_id, &policy, "accounts.refresh")
                    .await?;
                Ok(())
            }
            Self::ModelSync(actor) => models::authorize_sync(db, actor).await,
            Self::Scheduled(claim) => claim.authorize(db, account_id).await,
        }
    }
    async fn success(
        &self,
        db: &mut sqlx::SqliteConnection,
        store: &Store,
        id: &str,
    ) -> Result<()> {
        match self {
            Self::ModelSync(_) | Self::ScopedRefresh(_) => Ok(()),
            Self::Admin(_) => {
                super::recovery::change_on(db, store, id, super::recovery::Action::Recover).await
            }
            Self::Scheduled(claim) => {
                if let Some(snapshot) = &claim.recovery {
                    let current = repo::load(db, id)
                        .await?
                        .ok_or(super::Error::AccountNotFound)?;
                    snapshot.0.set(current).map_err(|_| super::Error::Storage)?;
                }
                Ok(())
            }
        }
    }
}

#[derive(Default, Clone)]
pub(super) struct RecoverySnapshot(std::sync::Arc<std::sync::OnceLock<repo::Account>>);
impl RecoverySnapshot {
    pub(super) async fn apply(
        &self,
        db: &mut sqlx::SqliteConnection,
        store: &Store,
        id: &str,
    ) -> Result<()> {
        if let Some(expected) = self.0.get()
            && repo::load(db, id).await?.as_ref() == Some(expected)
        {
            super::recovery::change_on(db, store, id, super::recovery::Action::Recover).await?;
        }
        Ok(())
    }
}
// Kept only on the internal response so the runner can check text joined across SSE frames.
#[derive(Clone)]
pub(super) struct HistoryFilter(pub(super) std::sync::Arc<dyn Fn(&str) -> bool + Send + Sync>);

pub(super) async fn scheduled(
    store: Store,
    claim: super::scheduled_tests::Claim,
    id: String,
    model_id: String,
) -> Result<Response> {
    run(
        store,
        ProbeActor::Scheduled(claim),
        id,
        Input {
            model_id,
            ..Input::default()
        },
    )
    .await
}

pub(super) async fn handle(
    State(store): State<Store>,
    admin: super::FullAdmin,
    Path(raw): Path<String>,
    body: Bytes,
) -> Result<Response> {
    let id = account_id(&raw)?;
    let request = serde_json::from_slice::<Input>(&body).unwrap_or_default();
    run(store, ProbeActor::Admin(admin), id, request).await
}

async fn run(store: Store, who: ProbeActor, id: String, request: Input) -> Result<Response> {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(180);
    let mut tx = store.0.begin().await?;
    who.authorize(&mut tx, &id).await?;
    if dispatch::retired(&request.model_id) {
        return Ok(failed(
            "GPT-5.4 and GPT-5.5 model families have been retired",
        ));
    }
    let Some(mut account) = repo::load(&mut tx, &id).await? else {
        return Ok(failed("Account not found"));
    };
    let openai_oauth = matches!(account.kind.as_str(), "oauth" | "setup-token");
    if !super::managed_platform(&account.platform) || (!openai_oauth && account.kind != "apikey") {
        return Ok(failed("This account test mode is not yet supported"));
    }
    let fields = crypto::open(&store.1, &id, &account.envelope)?;
    if let Err(message) = super::protection::validate_integrity(fields.extra.as_ref()) {
        return Ok(failed(message));
    }
    // A protected manual text probe has the same eligibility as native HTTP.
    // Keep background jobs, fingerprint jobs and inherited credentials separate.
    let protected = fields
        .extra
        .as_ref()
        .is_some_and(|extra| requires_protection(&account.platform, &account.kind, extra));
    const UNSUPPORTED: &str =
        "This account protection mode is not yet supported for connection tests";
    if protected
        && !(matches!(&who, ProbeActor::Admin(_))
            && openai_oauth
            && account.parent_id.is_none()
            && fields
                .extra
                .as_ref()
                .is_some_and(|extra| openai::supports_text_probe(extra, &request)))
    {
        return Ok(failed(UNSUPPORTED));
    }
    let proxy = match &account.proxy_id {
        Some(id) => Some(proxies::ForwardProxy::load(&mut tx, &store.1, id).await?),
        None => None,
    };
    let prepared = if openai_oauth {
        let parent = if let Some(owner) = &account.parent_id {
            let Some(envelope) = account.parent_envelope.as_deref() else {
                return Ok(failed("Failed to resolve account credentials"));
            };
            Some(crypto::open(&store.1, owner, envelope)?)
        } else {
            None
        };
        openai::oauth(&id, &fields, parent.as_ref().unwrap_or(&fields), &request)
    } else {
        let Some(key) = fields
            .credentials
            .get("api_key")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        else {
            return Ok(failed("No API key available"));
        };
        openai::build(&id, &fields, &request, key, &store.8.url_allowlist)
    };
    tx.commit().await?;
    let ProbeRequest {
        mode,
        model,
        url,
        headers,
        payload,
    } = match prepared {
        Ok(probe) => probe,
        Err(message) => return Ok(failed(message)),
    };
    if protected && mode != Mode::Responses {
        return Ok(failed(UNSUPPORTED));
    }
    let image_notice = match mode {
        Mode::OAuthImage(transport) => Some(transport.notice(&payload)),
        _ => None,
    };
    let start = json!({"type":"test_start","model":model});
    let (output, receiver) = tokio::sync::mpsc::channel(4);
    let proxy = proxy.map(std::sync::Arc::new);
    let filter = if matches!(&who, ProbeActor::Scheduled(_)) {
        let credentials = fields.credentials.clone();
        let url = url.clone();
        let headers = headers.clone();
        let proxy = proxy.clone();
        Some(HistoryFilter(std::sync::Arc::new(move |text| {
            super::probe_account::echoes_secret(
                &credentials,
                Some(&url),
                proxy.as_deref(),
                &headers,
                text,
            ) || bedrock::echoes_credentials(&credentials, text)
        })))
    } else {
        None
    };
    let work = async move {
        let admission = repo::ready_to_send(&store, &who, &id, &account).await;
        let failure = match admission {
            Ok(true) => None,
            Ok(false) => Some("Account changed during connection test"),
            Err(_) => Some("Unable to authorize account test"),
        };
        if let Some(message) = failure {
            let _ = output.send(error(message)).await;
            return;
        }
        let echoes_secret = |text: &str| {
            super::probe_account::echoes_secret(
                &fields.credentials,
                Some(&url),
                proxy.as_deref(),
                &headers,
                text,
            )
        };
        let send = async {
            let client =
                transport(&store, &url, proxy.as_deref(), account.platform == "openai").await?;
            let upstream = client.client.post(url.clone());
            let upstream = if mode == Mode::Image {
                use crate::image_request::{Endpoint, ImageRequest};
                let Value::Object(object) = payload else {
                    return Err("Invalid Images request");
                };
                let wire = ImageRequest::json(Endpoint::Generations, object)
                    .map_err(|_| "Invalid Images request")?
                    .into_wire(&model)?;
                upstream.headers(headers.clone()).body(wire.bytes)
            } else {
                let body = payload.to_string();
                if protected {
                    openai::check_text_wire(&fields, &request, body.as_bytes())?;
                }
                upstream.headers(headers.clone()).body(body)
            };
            let response = client
                .send(&store, upstream)
                .await
                .map_err(|_| "Request failed")?;
            let status = response.status().as_u16();
            if mode == Mode::Compact {
                return Ok(compact::Observation::read(response).await);
            }
            if let Mode::OAuthImage(transport) = mode {
                return Ok(transport
                    .observe(
                        response,
                        store.8.response_read_limit(),
                        &output,
                        echoes_secret,
                    )
                    .await);
            }
            if openai_oauth && mode == Mode::Responses && account.parent_id.is_none() {
                match repo::observe_oauth_headers(
                    &store,
                    &who,
                    &id,
                    &mut account,
                    response.headers(),
                )
                .await
                {
                    Ok(false) => return Err("Account changed during connection test"),
                    Err(_) => return Err("Failed to save account test result"),
                    Ok(true) => {}
                }
            }
            if status != 200 {
                if matches!(mode, Mode::Responses | Mode::Chat) {
                    return Ok(compact::Observation::read(response).await);
                }
                return Ok(compact::Observation::unavailable(&format!(
                    "API returned {status}"
                )));
            }
            let limit = store.8.response_read_limit();
            if mode == Mode::Image {
                image::forward(response, limit, &output).await?;
            } else {
                let line_limit = if mode == Mode::Gemini { limit } else { 2 << 20 };
                text::forward(mode, response, &output, line_limit, &echoes_secret).await?;
            }
            Ok::<_, &'static str>(compact::Observation::completed())
        };
        let mut observation = match tokio::time::timeout_at(deadline, send).await {
            Ok(Ok(result)) => result,
            Ok(Err(message)) => compact::Observation::unavailable(message),
            Err(_) => compact::Observation::unavailable("ACCOUNT_TEST_TIMEOUT"),
        };
        if openai_oauth && account.parent_id.is_some() {
            // The provider response describes the global quota, even on a Spark request.
            observation.windows.clear();
            observation.reset = None;
            observation.plan = None;
        }
        if observation.plan.as_deref().is_some_and(echoes_secret) {
            observation.plan = None;
        }
        let event = match repo::save(&store, &who, &id, &account, &observation, mode).await {
            Ok(true)
                if observation.success()
                    || mode != Mode::Compact && observation.status == Some(200) =>
            {
                let notice = match mode {
                    Mode::Compact => Some(
                        json!({"type":"content","text":"Compact probe succeeded (native remote compaction v2)"}),
                    ),
                    Mode::Chat => Some(json!({"type":"status","text":text::CHAT_DONE})),
                    Mode::Grok(_)
                    | Mode::Bedrock
                    | Mode::Claude
                    | Mode::Responses
                    | Mode::Image
                    | Mode::OAuthImage(_)
                    | Mode::Gemini
                    | Mode::TypeSafe => None,
                };
                if let Some(notice) = notice {
                    let _ = output.send(notice).await;
                }
                json!({"type":"test_complete","success":true})
            }
            Ok(true) => error(&observation.message),
            Ok(false) => error("Account changed during connection test"),
            Err(_) => error("Failed to save account test result"),
        };
        let _ = output.send(event).await;
    };
    let initial = std::iter::once(start)
        .chain((mode == Mode::Chat).then(|| json!({"type":"status","text":text::CHAT_START})));

    let initial = initial.chain(image_notice.map(|text| json!({"type":"content","text":text})));
    let messages = stream::unfold(receiver, |mut receiver| async move {
        receiver.recv().await.map(|event| (event, receiver))
    });
    // Drive both the producer and bounded receiver through the response body.
    // Dropping the body drops the HTTP request and any pending database work.
    let producer = stream::once(work).filter_map(|()| std::future::ready(None));
    let mut response = events(stream::iter(initial).chain(stream::select(producer, messages)));
    if let Some(filter) = filter {
        response.extensions_mut().insert(filter);
    }
    Ok(response)
}

async fn transport(
    store: &Store,
    url: &reqwest::Url,
    proxy: Option<&proxies::ForwardProxy>,
    openai: bool,
) -> std::result::Result<crate::gemini_config::Transport, &'static str> {
    let mut client = reqwest::Client::builder()
        .no_proxy()
        .retry(reqwest::retry::never())
        .redirect(reqwest::redirect::Policy::none());
    if let Some(proxy) = proxy {
        client = client.proxy(proxy.route.clone());
    }
    let builder = models::check_destination(client, url, store.8.url_allowlist.allow_private_hosts)
        .await
        .map_err(|_| "Invalid upstream destination")?;
    store
        .8
        .openai_http2
        .client(builder, openai, proxy.and_then(|p| p.http_proxy_key))
        .map_err(|_| "Invalid client configuration")
}

pub(super) fn requires_protection(
    platform: &str,
    kind: &str,
    extra: &serde_json::Map<String, serde_json::Value>,
) -> bool {
    let marker = extra.get("anti_degrade");
    !super::protection::native_concurrency(extra)
        && marker.is_some_and(|m| {
            m["enabled"] == true
                || m["enabled"] == "true"
                || m.get("policy_version").is_some() && m["enabled"] != false
        })
        || super::protection::validate_integrity(Some(extra)).is_err()
        // Only Codex subscription probes rewrite identity metadata before sending the body.
        || platform == "openai" && matches!(kind, "oauth" | "setup-token")
            && super::protection::Check::effective(platform, kind, extra).is_some()
}

#[cfg(test)]
mod probe_protection_tests {
    use super::*;

    #[test]
    fn integrity_settings_distinguish_key_probes_from_subscription_requests() {
        for mode in ["observe", "enforce"] {
            let extra = json!({"request_integrity_mode": mode});
            let extra = extra.as_object().unwrap();
            assert!(!requires_protection("openai", "apikey", extra));
            for kind in ["oauth", "setup-token"] {
                assert!(requires_protection("openai", kind, extra));
            }
        }
        for extra in [
            json!({"request_integrity_mode": 1}),
            json!({"request_integrity_mode": "enforce", "anti_degrade": {"enabled": true}}),
        ] {
            assert!(requires_protection(
                "openai",
                "apikey",
                extra.as_object().unwrap()
            ));
        }
    }
}
