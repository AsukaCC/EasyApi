//! Per-proxy protocol policy for the OpenAI HTTP upstream profile.
use super::parse_switch;
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Protocol {
    Http1,
    OpenAiHttp2,
}

pub(crate) type ProxyKey = [u8; 32];

#[derive(Default)]
struct Failures {
    window: Option<Instant>,
    count: u64,
    fallback: Option<Instant>,
}
impl Failures {
    fn active(&self, now: Instant, ttl: Duration) -> bool {
        self.fallback
            .is_some_and(|start| now.saturating_duration_since(start) < ttl)
    }
    fn recent(&self, now: Instant, window: Duration, ttl: Duration) -> bool {
        self.active(now, ttl)
            || self
                .window
                .is_some_and(|start| now.saturating_duration_since(start) <= window)
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub(crate) struct OpenAiHttp2 {
    enabled: Option<bool>,
    allow_proxy_fallback_to_http1: Option<bool>,
    fallback_error_threshold: i64,
    fallback_window_seconds: i64,
    fallback_ttl_seconds: i64,
    #[serde(skip)]
    failures: Mutex<HashMap<ProxyKey, Failures>>,
}

#[derive(Clone)]
pub(crate) struct Transport {
    pub(crate) client: reqwest::Client,
    feedback: Option<ProxyKey>,
}
impl Transport {
    pub(crate) fn new(client: reqwest::Client, feedback: Option<ProxyKey>) -> Self {
        Self { client, feedback }
    }
    pub(crate) async fn execute(
        &self,
        store: &crate::Store,
        request: reqwest::Request,
    ) -> reqwest::Result<reqwest::Response> {
        let outcome = self.client.execute(request).await;
        if store
            .8
            .openai_http2
            .observe(self.feedback.as_ref(), &outcome)
        {
            store.log_warning(
                "gateway.upstream",
                "OpenAI HTTP/2 compatibility failures activated proxy HTTP/1.1 fallback",
            );
        }
        outcome
    }

    pub(crate) async fn send(
        &self,
        store: &crate::Store,
        request: reqwest::RequestBuilder,
    ) -> reqwest::Result<reqwest::Response> {
        self.execute(store, request.build()?).await
    }
}
impl Protocol {
    pub(crate) fn build(
        self,
        builder: reqwest::ClientBuilder,
        key: Option<ProxyKey>,
    ) -> reqwest::Result<Transport> {
        let builder = match self {
            Self::Http1 => builder.http1_only(),
            Self::OpenAiHttp2 => builder
                .http2_keep_alive_interval(Duration::from_secs(15))
                .http2_keep_alive_timeout(Duration::from_secs(15))
                .http2_keep_alive_while_idle(true),
        };
        Ok(Transport {
            client: builder.build()?,
            feedback: key.filter(|_| self == Self::OpenAiHttp2),
        })
    }
}

impl OpenAiHttp2 {
    pub(crate) fn client(
        &self,
        builder: reqwest::ClientBuilder,
        openai: bool,
        key: Option<ProxyKey>,
    ) -> reqwest::Result<Transport> {
        self.protocol(openai, key.as_ref()).build(builder, key)
    }

    pub(super) fn configure(&mut self, get: impl Fn(&str) -> Option<String>) -> Result<()> {
        for (name, field) in [
            ("GATEWAY_OPENAI_HTTP2_ENABLED", &mut self.enabled),
            (
                "GATEWAY_OPENAI_HTTP2_ALLOW_PROXY_FALLBACK_TO_HTTP1",
                &mut self.allow_proxy_fallback_to_http1,
            ),
        ] {
            if let Some(value) = get(name) {
                *field = Some(parse_switch(&value, name)?);
            }
        }
        for (name, field) in [
            (
                "FALLBACK_ERROR_THRESHOLD",
                &mut self.fallback_error_threshold,
            ),
            ("FALLBACK_WINDOW_SECONDS", &mut self.fallback_window_seconds),
            ("FALLBACK_TTL_SECONDS", &mut self.fallback_ttl_seconds),
        ] {
            let key = format!("GATEWAY_OPENAI_HTTP2_{name}");
            if let Some(value) = get(&key) {
                *field = value.parse().with_context(|| format!("invalid {key}"))?;
            }
            ensure!(
                *field >= 0,
                "gateway.openai_http2.{} must be non-negative",
                name.to_ascii_lowercase()
            );
        }
        Ok(())
    }

    pub(crate) fn allow_fallback(&self) -> bool {
        self.allow_proxy_fallback_to_http1.unwrap_or(true)
    }
    fn window(&self) -> Duration {
        Duration::from_secs(positive(self.fallback_window_seconds, 60))
    }
    fn ttl(&self) -> Duration {
        Duration::from_secs(positive(self.fallback_ttl_seconds, 600))
    }

    pub(crate) fn protocol(&self, openai: bool, proxy: Option<&ProxyKey>) -> Protocol {
        if !openai || self.enabled == Some(false) {
            return Protocol::Http1;
        }
        if self.allow_fallback()
            && proxy.is_some_and(|key| {
                self.failures
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .get(key)
                    .is_some_and(|state| state.active(Instant::now(), self.ttl()))
            })
        {
            Protocol::Http1
        } else {
            Protocol::OpenAiHttp2
        }
    }

    fn failure(&self, key: ProxyKey, now: Instant) -> bool {
        let window = self.window();
        let ttl = self.ttl();
        let mut failures = self.failures.lock().unwrap_or_else(|e| e.into_inner());
        // Drop expired windows without retaining a credential-derived proxy index indefinitely.
        if failures.len() >= 256 {
            failures.retain(|_, state| state.recent(now, window, ttl));
        }
        let state = failures.entry(key).or_default();
        if state.active(now, ttl) {
            return false;
        }
        state.fallback = None;
        if state
            .window
            .is_none_or(|start| now.saturating_duration_since(start) > window)
        {
            state.window = Some(now);
            state.count = 0;
        }
        state.count = state.count.saturating_add(1);
        if state.count < positive(self.fallback_error_threshold, 2) {
            return false;
        }
        state.fallback = Some(now);
        state.window = None;
        state.count = 0;
        true
    }

    pub(crate) fn observe(
        &self,
        proxy: Option<&ProxyKey>,
        outcome: &reqwest::Result<reqwest::Response>,
    ) -> bool {
        let Some(&key) = proxy else {
            return false;
        };
        if !self.allow_fallback() || self.enabled == Some(false) {
            return false;
        }
        match outcome {
            Ok(_) => {
                let mut states = self.failures.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(state) = states.get_mut(&key) {
                    state.window = None;
                    state.count = 0;
                    if !state.active(Instant::now(), self.ttl()) {
                        states.remove(&key);
                    }
                }
                false
            }
            Err(error) if compatible_error(error) => self.failure(key, Instant::now()),
            _ => false,
        }
    }
}
fn positive(value: i64, default: u64) -> u64 {
    u64::try_from(value)
        .ok()
        .filter(|v| *v > 0)
        .unwrap_or(default)
}

fn compatible_error(error: &reqwest::Error) -> bool {
    if error.is_timeout() {
        return false;
    }
    std::error::Error::source(error).is_some_and(compatible_cause)
}

fn compatible_cause(error: &(dyn std::error::Error + 'static)) -> bool {
    let mut cause = Some(error);
    let mut compatible = false;
    while let Some(e) = cause {
        if e.downcast_ref::<std::io::Error>()
            .is_some_and(|e| e.kind() == std::io::ErrorKind::TimedOut)
        {
            return false;
        }
        let message = e.to_string().to_ascii_lowercase();
        if [
            "timeout awaiting response headers",
            "i/o timeout",
            "context deadline exceeded",
            "client.timeout exceeded while awaiting headers",
            "tls handshake timeout",
        ]
        .iter()
        .any(|s| message.contains(s))
        {
            return false;
        }
        compatible |= e
            .downcast_ref::<h2::Error>()
            .is_some_and(|e| e.is_go_away() || e.is_reset())
            || [
                "alpn",
                "no application protocol",
                "protocol error",
                "stream error",
                "goaway",
                "refused_stream",
                "frame too large",
            ]
            .iter()
            .any(|s| message.contains(s));
        cause = e.source();
    }
    compatible
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proxy_fallback_obeys_window_ttl_profile_and_success_reset() {
        let policy = OpenAiHttp2::default();
        let key = [1; 32];
        let other = [2; 32];
        let start = Instant::now();
        assert!(!policy.failure(key, start));
        assert!(!policy.failure(key, start + Duration::from_secs(61)));
        assert!(policy.failure(key, start + Duration::from_secs(121)));
        let failures = policy.failures.lock().unwrap();
        let state = failures.get(&key).unwrap();
        assert!(state.active(start + Duration::from_secs(720), policy.ttl()));
        assert!(!state.active(start + Duration::from_secs(721), policy.ttl()));
        drop(failures);
        assert_eq!(policy.protocol(true, Some(&other)), Protocol::OpenAiHttp2);
        assert_eq!(policy.protocol(false, Some(&key)), Protocol::Http1);
        assert!(!policy.failure(other, start));
        let response = reqwest::Response::from(axum::http::Response::new(""));
        policy.observe(Some(&other), &Ok(response));
        assert!(!policy.failure(other, start));
    }

    #[test]
    fn h2_resets_and_alpn_failures_count_but_timeouts_do_not() {
        let reset = h2::Error::from(h2::Reason::REFUSED_STREAM);
        assert!(compatible_cause(&reset));
        let alpn = std::io::Error::other("no application protocol");
        assert!(compatible_cause(&alpn));
        let timeout = std::io::Error::new(std::io::ErrorKind::TimedOut, reset);
        assert!(!compatible_cause(&timeout));
        assert!(!compatible_cause(&std::io::Error::other(
            "connection refused"
        )));
    }

    #[test]
    fn config_overrides_and_zero_values_follow_the_fixed_defaults() {
        let mut policy: OpenAiHttp2 = serde_yaml_ng::from_str(
            "enabled: false\nfallback_ttl_seconds: 12\nfallback_window_seconds: 0",
        )
        .unwrap();
        assert_eq!(policy.protocol(true, None), Protocol::Http1);
        policy
            .configure(|key| (key == "GATEWAY_OPENAI_HTTP2_ENABLED").then(|| "true".into()))
            .unwrap();
        assert_eq!(policy.protocol(true, None), Protocol::OpenAiHttp2);
        assert_eq!(policy.window(), Duration::from_secs(60));
        assert_eq!(policy.ttl(), Duration::from_secs(12));
        assert!(
            policy
                .configure(
                    |key| (key == "GATEWAY_OPENAI_HTTP2_FALLBACK_ERROR_THRESHOLD")
                        .then(|| "-1".into())
                )
                .is_err()
        );
    }
}
