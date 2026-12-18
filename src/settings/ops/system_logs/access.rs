use super::{output::Level, sink::Sink};
use crate::Store;
use axum::{
    body::Body,
    extract::{ConnectInfo, MatchedPath, Request, State},
    http::{HeaderValue, Version},
    middleware::Next,
    response::Response,
};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use std::{
    net::{IpAddr, SocketAddr},
    sync::{Arc, Mutex, OnceLock},
    time::Instant,
};

pub(crate) mod timings;

#[derive(Clone, Default)]
struct Dimensions {
    timings: Option<timings::Timings>,
    rejection: Option<&'static str>,
    account: Option<String>,
    platform: Option<String>,
    model: Option<String>,
    upstream_model: Option<String>,
    upstream_endpoint: Option<&'static str>,
    gateway: bool,
    request_id: String,
    client_request_id: String,
    request_path: String,
    user_agent: String,
}
tokio::task_local! {static DIMENSIONS:Arc<Mutex<Dimensions>>;}
#[derive(Clone)]
pub(crate) struct Context(Option<Arc<Mutex<Dimensions>>>);
impl Context {
    pub(crate) fn current() -> Self {
        Self(DIMENSIONS.try_with(Clone::clone).ok())
    }
    pub(crate) fn error_fields(&self) -> Value {
        let Some(inner) = self.0.as_ref() else {
            return json!({});
        };
        let d = inner.lock().unwrap_or_else(|e| e.into_inner());
        let mut value = json!({"request_id":d.request_id,"client_request_id":d.client_request_id,"user_agent":d.user_agent});
        if !d.request_path.is_empty() {
            value["request_path"] = json!(d.request_path);
        }
        if let Some(id) = &d.account {
            value["account_id"] = json!(id);
        }
        if let Some(endpoint) = d.upstream_endpoint {
            value["upstream_endpoint"] = json!(endpoint);
        }
        if let Some(model) = &d.upstream_model {
            value["upstream_model"] = json!(model);
        }
        if let Some(timings) = &d.timings {
            timings.add_fields(&mut value);
        }
        value
    }
    pub(crate) async fn run<F: std::future::Future>(self, task: F) -> F::Output {
        match self.0 {
            Some(ctx) => DIMENSIONS.scope(ctx, task).await,
            None => task.await,
        }
    }
}
#[derive(Clone, Default)]
pub(crate) struct UpgradeLifetime(Arc<OnceLock<Completion>>);
pub(crate) fn admitted_gateway() {
    let _ = DIMENSIONS.try_with(|s| s.lock().unwrap_or_else(|e| e.into_inner()).gateway = true);
}
pub(crate) fn request_id() -> String {
    DIMENSIONS
        .try_with(|s| {
            s.lock()
                .unwrap_or_else(|e| e.into_inner())
                .request_id
                .clone()
        })
        .unwrap_or_default()
}
pub(crate) fn client_request_id(id: &str) {
    let _ = DIMENSIONS.try_with(|s| {
        s.lock()
            .unwrap_or_else(|e| e.into_inner())
            .client_request_id = id.to_owned()
    });
}
pub(crate) fn rejected(reason: &'static str) {
    let _ = DIMENSIONS
        .try_with(|s| s.lock().unwrap_or_else(|e| e.into_inner()).rejection = Some(reason));
}
pub(crate) fn selected(
    account: &str,
    platform: &str,
    model: &str,
    upstream_model: &str,
    endpoint: &'static str,
) {
    selected_route(account, platform, model, Some((upstream_model, endpoint)));
}

pub(crate) fn selected_route(
    account: &str,
    platform: &str,
    model: &str,
    upstream: Option<(&str, &'static str)>,
) {
    let _ = DIMENSIONS.try_with(|s| {
        let mut d = s.lock().unwrap_or_else(|e| e.into_inner());
        d.account = uuid::Uuid::parse_str(account).ok().map(|v| v.to_string());
        d.platform = Some(crate::ops_log_redact::field("platform", platform));
        d.upstream_model = upstream.map(|(upstream_model, _)| {
            if crate::ops_log_redact::is_public_model(upstream_model) {
                upstream_model.into()
            } else {
                crate::ops_log_redact::field("model", upstream_model)
            }
        });
        d.upstream_endpoint = upstream.map(|(_, endpoint)| endpoint);
        d.model = Some(if crate::ops_log_redact::is_public_model(model) {
            model.to_owned()
        } else {
            crate::ops_log_redact::field("model", model)
        });
    });
}

#[derive(Clone, Copy)]
pub(crate) struct Peer(pub Option<IpAddr>);

struct Completion {
    sink: Arc<Sink>,
    start: Instant,
    status: u16,
    fields: Value,
    dimensions: Arc<Mutex<Dimensions>>,
}
impl Drop for Completion {
    fn drop(&mut self) {
        let dimensions = self
            .dimensions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        if let Some(reason) = dimensions.rejection {
            let (allowed, dropped) = self
                .sink
                .output
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .allow_rejection();
            if dropped > 0 {
                self.sink.emit(
                    Level::Info,
                    "http.access",
                    "ingress rejection access logs dropped",
                    json!({"dropped_count":dropped}),
                    true,
                );
            }
            if !allowed {
                return;
            }
            self.fields["ingress_reject_reason"] = json!(reason);
        }
        for (name, value) in [
            ("account_id", dimensions.account),
            ("platform", dimensions.platform),
            ("model", dimensions.model),
        ] {
            if let Some(v) = value {
                self.fields[name] = json!(v);
            }
        }
        self.fields["latency_ms"] = json!(self.start.elapsed().as_millis() as u64);
        self.fields["completed_at"] = json!(chrono::DateTime::<chrono::Utc>::from(
            std::time::SystemTime::now()
        ));
        self.fields["status_code"] = json!(self.status);
        self.sink.emit(
            Level::Info,
            "http.access",
            "http request completed",
            self.fields.take(),
            dimensions.rejection.is_some(),
        );
    }
}

fn correlation(raw: Option<&HeaderValue>) -> HeaderValue {
    raw.and_then(|h| h.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= 64)
        .and_then(|s| HeaderValue::from_str(s).ok())
        .unwrap_or_else(|| {
            uuid::Uuid::new_v4()
                .to_string()
                .parse()
                .expect("UUID header")
        })
}
pub(crate) async fn middleware(
    State(store): State<Store>,
    mut req: Request,
    next: Next,
) -> Response {
    let start = Instant::now();
    let request_id = correlation(req.headers().get("x-request-id"));
    let route = req
        .extensions()
        .get::<MatchedPath>()
        .map(|p| p.as_str())
        .unwrap_or("")
        .to_owned();
    if matches!(route.as_str(), "/health" | "/setup/status") {
        let mut response = next.run(req).await;
        response
            .headers_mut()
            .entry("x-request-id")
            .or_insert(request_id);
        return response;
    }
    let direct = req
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|v| v.0.ip().to_canonical());
    let proxies = req.extensions().get::<crate::TrustedProxies>();
    let fallback = direct.map(|ip| proxies.map_or(ip, |p| p.client_ip(ip, req.headers())));
    // No forwarding override is possible when no header value contains an IP literal.
    let (peer, resolved) = if crate::client_ip::may_forward(req.headers()) {
        let result = match store.0.acquire().await {
            Ok(mut db) => {
                crate::settings::reported_ip(&mut db, req.headers(), direct, proxies).await
            }
            Err(error) => Err(error),
        };
        match result {
            Ok(ip) => (ip, true),
            Err(_) => (fallback, false),
        }
    } else {
        (fallback, true)
    };
    if resolved {
        req.extensions_mut().insert(Peer(peer));
    }
    let upgrade =
        if req.headers().contains_key("upgrade") || req.method() == axum::http::Method::CONNECT {
            let hold = UpgradeLifetime::default();
            req.extensions_mut().insert(hold.clone());
            Some(hold)
        } else {
            None
        };
    let id = request_id.to_str().unwrap_or("");
    let secret_in_id = ["authorization", "x-api-key", "x-goog-api-key", "cookie"]
        .iter()
        .filter_map(|k| req.headers().get(*k)?.to_str().ok())
        .any(|value| value.contains(id))
        || crate::settings::ops::ws::browser_jwt(req.headers())
            .is_some_and(|token| token.contains(id));
    let safe_id = if secret_in_id {
        "[redacted]".to_string()
    } else {
        crate::ops_log_redact::field("request_id", id)
    };
    let mut fields = json!({"request_id":safe_id,
    "path":route,"client_ip":peer.map(|v|v.to_string()).unwrap_or_default(),
    "method":crate::monitor_sample(req.method().as_str()),"protocol":match req.version(){
        Version::HTTP_09=>"HTTP/0.9",Version::HTTP_10=>"HTTP/1.0",Version::HTTP_2=>"HTTP/2.0",Version::HTTP_3=>"HTTP/3.0",_=>"HTTP/1.1"
    }});
    let fallback_client_id = correlation(None);
    let dimensions = Arc::new(Mutex::new(Dimensions {
        request_id: if safe_id != id {
            String::new()
        } else {
            safe_id
        },
        client_request_id: fallback_client_id.to_str().unwrap_or_default().into(),
        request_path: route,
        user_agent: req
            .headers()
            .get("user-agent")
            .and_then(|h| h.to_str().ok())
            .map(crate::monitor_sample)
            .unwrap_or_default(),
        ..Default::default()
    }));
    let mut response = DIMENSIONS.scope(dimensions.clone(), next.run(req)).await;
    response
        .headers_mut()
        .entry("x-request-id")
        .or_insert(request_id);
    if dimensions.lock().unwrap_or_else(|e| e.into_inner()).gateway {
        let id = response
            .headers_mut()
            .entry("x-client-request-id")
            .or_insert(fallback_client_id);
        fields["client_request_id"] = json!(crate::ops_log_redact::field(
            "client_request_id",
            id.to_str().unwrap_or("")
        ));
    }
    let finished = Completion {
        sink: store.2.system_logs.clone(),
        status: response.status().as_u16(),
        start,
        fields,
        dimensions,
    };
    if let Some(hold) = upgrade {
        let _ = hold.0.set(finished);
        return keep_until_disposed(response, hold);
    }
    keep_until_disposed(response, finished)
}

fn keep_until_disposed<T: Send + Sync + 'static>(response: Response, guard: T) -> Response {
    // MapErr delegates size_hint, is_end_stream, trailers and all frames unchanged.
    response.map(|body| {
        Body::new(body.map_err(move |err| {
            let _guard = &guard;
            err
        }))
    })
}
