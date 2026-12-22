mod dashboard_aggregation;
mod grok_free_quota;
pub(crate) use grok_free_quota::FreeQuota;
mod idempotency;
mod usage_cleanup;
pub(crate) mod user_message_queue;
pub(crate) use dashboard_aggregation::Aggregation;
mod image_concurrency;
mod image_tasks;
pub(crate) use gateway_core::policy as openai_gateway;
mod openai_http2;
mod openai_ws;
pub(crate) mod scheduler_weights;
pub(crate) use image_concurrency::ImageConcurrency;
use image_tasks::ImageTaskQueue;
pub(crate) use openai_http2::{OpenAiHttp2, Protocol, ProxyKey, Transport};
pub(crate) use openai_ws::{OpenAiWs, WsMode};
mod key_auth;
mod logging;
pub(crate) use key_auth::{InvalidAbuse, KeyAuth};
mod slot_wait;
pub(crate) use slot_wait::duration as positive_duration;
mod sse;
mod token_refresh;
mod upstream;
use crate::Store;
use anyhow::{Context, Result};
use serde::Deserialize;
pub(crate) use sse::SseLimits;
use std::collections::HashSet;
use std::{env, fs::File, io::ErrorKind, path::PathBuf};
pub(crate) use upstream::{UpstreamPolicy, safe_path_segment};

#[derive(Default, Deserialize)]
#[serde(default)]
struct Document {
    billing: Billing,
    cors: Cors,
    idempotency: idempotency::Config,
    usage_cleanup: usage_cleanup::Config,
    dashboard_aggregation: Aggregation,
    run_mode: Option<String>,
    simple_mode_key_rate_limit_enabled: bool,
    #[serde(deserialize_with = "crate::settings::object_storage::Image::deployment")]
    image_storage: crate::settings::object_storage::Image,
    timezone: Option<String>,
    concurrency: Concurrency,
    token_refresh: token_refresh::TokenRefresh,
    pricing: crate::model_channels::PricingConfig,
    update: Update,
    ops: Ops,
    log: logging::Log,
    api_key_auth_cache: KeyAuth,
    security: Security,
    gemini: Gemini,
    rate_limit: RateLimit,
    gateway: Gateway,
}

#[derive(Default, Deserialize)]
struct Billing {
    minimum_balance_reserve: Option<String>,
}

impl Billing {
    fn reserve(&self, native: Option<String>, legacy: Option<String>) -> Result<String> {
        if let Some(raw) = native {
            return Ok(raw);
        }
        let raw = legacy
            .as_deref()
            .or(self.minimum_balance_reserve.as_deref())
            .unwrap_or("0.000001");
        let value: bigdecimal::BigDecimal = raw
            .trim()
            .parse()
            .context("invalid billing.minimum_balance_reserve")?;
        anyhow::ensure!(
            value >= 0 && value < 1_000_000_000_000_i64,
            "billing.minimum_balance_reserve is outside the supported wallet range"
        );
        // Balances have eight decimal places. A finer positive threshold must still
        // reject the last representable balance below it.
        if value == 0 {
            return Ok("0".into());
        }
        if value < bigdecimal::BigDecimal::new(1.into(), 8) {
            return Ok("0.00000001".into());
        }
        Ok(value
            .with_scale_round(8, bigdecimal::RoundingMode::Ceiling)
            .to_plain_string())
    }
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Cors {
    allowed_origins: Vec<String>,
}

#[derive(Default, Deserialize)]
struct Concurrency {
    ping_interval: Option<u64>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub(crate) struct Ops {
    pub enabled: Option<bool>,
    pub cleanup: Cleanup,
    pub aggregation: OpsToggle,
    pub use_preaggregated_tables: Option<bool>,
}
#[derive(Default, Deserialize)]
#[serde(default)]
pub(crate) struct Cleanup {
    pub enabled: Option<bool>,
    pub system_log_retention_days: Option<i64>,
    pub schedule: Option<String>,
    pub error_log_retention_days: Option<i64>,
    pub minute_metrics_retention_days: Option<i64>,
    pub hourly_metrics_retention_days: Option<i64>,
}
#[derive(Default, Deserialize)]
#[serde(default)]
pub(crate) struct OpsToggle {
    pub enabled: Option<bool>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Update {
    proxy_url: String,
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct ProxyFallback {
    allow_direct_on_error: bool,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Security {
    proxy_fallback: ProxyFallback,
    url_allowlist: UpstreamPolicy,
    response_headers: ResponseHeaders,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub(crate) struct ResponseHeaders {
    enabled: Option<bool>,
    #[serde(deserialize_with = "header_names")]
    additional_allowed: HashSet<String>,
    #[serde(deserialize_with = "header_names")]
    force_remove: HashSet<String>,
}

fn normalized_names<'a>(names: impl Iterator<Item = &'a str>) -> HashSet<String> {
    names
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_ascii_lowercase)
        .collect()
}

fn header_names<'de, D: serde::Deserializer<'de>>(
    de: D,
) -> std::result::Result<HashSet<String>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Names {
        List(Vec<String>),
        Text(String),
    }
    Ok(match Option::<Names>::deserialize(de)? {
        Some(Names::List(names)) => normalized_names(names.iter().map(String::as_str)),
        Some(Names::Text(names)) => normalized_names(names.split(',')),
        None => HashSet::new(),
    })
}

pub(crate) fn parse_switch(raw: &str, key: &str) -> Result<bool> {
    match raw {
        "1" | "t" | "T" | "true" | "TRUE" | "True" => Ok(true),
        "0" | "f" | "F" | "false" | "FALSE" | "False" => Ok(false),
        _ => anyhow::bail!("invalid {key} switch"),
    }
}

impl ResponseHeaders {
    pub(crate) fn enabled(&self) -> bool {
        self.enabled != Some(false)
    }

    pub(crate) fn allows(&self, name: &str, default: bool) -> bool {
        if !self.enabled() {
            return default;
        }
        !self.force_remove.contains(name) && (default || self.additional_allowed.contains(name))
    }

    fn apply_env(&mut self, get: impl Fn(&str) -> Option<String>) -> Result<()> {
        if let Some(raw) = get("SECURITY_RESPONSE_HEADERS_ENABLED") {
            self.enabled = Some(parse_switch(&raw, "response header filter")?);
        }
        if let Some(names) = get("SECURITY_RESPONSE_HEADERS_ADDITIONAL_ALLOWED") {
            self.additional_allowed = normalized_names(names.split(','));
        }
        if let Some(names) = get("SECURITY_RESPONSE_HEADERS_FORCE_REMOVE") {
            self.force_remove = normalized_names(names.split(','));
        }
        Ok(())
    }
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Gateway {
    user_message_queue: user_message_queue::Config,
    grok: Grok,
    openai_http2: OpenAiHttp2,
    image_task_queue: ImageTaskQueue,
    image_concurrency: ImageConcurrency,
    cn_providers: CnProviders,
    min_output_tokens: Option<i64>,
    max_body_size: Option<usize>,
    text_max_body_size: Option<usize>,
    retry_after_max_seconds: Option<i64>,
    failover_on_400: bool,
    force_codex_cli: bool,
    max_account_switches: Option<i64>,
    max_account_switches_gemini: Option<i64>,
    max_same_account_retries_gemini: Option<u8>,
    antigravity_fallback_cooldown_minutes: Option<i64>,
    upstream_response_read_max_bytes: Option<i64>,
    log_upstream_error_body: Option<bool>,
    log_upstream_error_body_max_bytes: Option<i64>,
    scheduling: Scheduling,
    openai_scheduler: scheduler_weights::StickyEscape,
    openai_gateway: openai_gateway::Policy,
    openai_ws: OpenAiWs,
    #[serde(flatten)]
    timing: StreamTiming,
    #[serde(flatten)]
    sse_limits: SseLimits,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Grok {
    #[serde(flatten)]
    free_quota: grok_free_quota::Config,
    password_auth_enabled: serde_json::Value,
}

impl Grok {
    fn password_enabled(&self, override_value: Option<&str>) -> Result<bool> {
        const KEY: &str = "gateway.grok.password_auth_enabled";
        if let Some(raw) = override_value {
            return parse_switch(raw, KEY);
        }
        match &self.password_auth_enabled {
            serde_json::Value::Null => Ok(false),
            serde_json::Value::Bool(on) => Ok(*on),
            serde_json::Value::String(s) if s.is_empty() => Ok(false),
            serde_json::Value::String(s) => parse_switch(s, KEY),
            serde_json::Value::Number(n) => Ok(n
                .as_f64()
                .context("invalid Grok password authorization switch")?
                != 0.0),
            _ => anyhow::bail!("invalid {KEY} switch"),
        }
    }
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Scheduling {
    load_batch_enabled: Option<bool>,
    outbox_poll_interval_seconds: Option<std::num::NonZeroU32>,
    sticky_session_wait_timeout: Option<String>,
    sticky_session_max_waiting: Option<u32>,
    fallback_wait_timeout: Option<String>,
    fallback_max_waiting: Option<u32>,
    prefer_soonest_reset: bool,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(default)]
pub(crate) struct StreamTiming {
    openai_first_output_timeout_seconds: u64,
    openai_high_effort_first_output_timeout_seconds: u64,
    pub response_header_timeout: u64,
    pub image_stream_data_interval_timeout: u64,
    pub image_stream_keepalive_interval: u64,
    pub image_nonstream_keepalive_interval: u64,
    pub stream_data_interval_timeout: u64,
    pub stream_keepalive_interval: u64,
}
impl Default for StreamTiming {
    fn default() -> Self {
        Self {
            openai_first_output_timeout_seconds: 0,
            openai_high_effort_first_output_timeout_seconds: 0,
            response_header_timeout: 600,
            image_stream_data_interval_timeout: 900,
            image_stream_keepalive_interval: 10,
            image_nonstream_keepalive_interval: 0,
            stream_data_interval_timeout: 180,
            stream_keepalive_interval: 10,
        }
    }
}
impl StreamTiming {
    pub(crate) fn first_output(self, effort: Option<&str>) -> Option<std::time::Duration> {
        let base = self.openai_first_output_timeout_seconds;
        if base == 0 {
            return None;
        }
        let high = self.openai_high_effort_first_output_timeout_seconds;
        let seconds = if high > 0 && matches!(effort, Some("high" | "max" | "xhigh")) {
            high
        } else {
            base
        };
        Some(std::time::Duration::from_secs(seconds))
    }
    fn configure(&mut self, get: impl Fn(&str) -> Option<String>) -> Result<()> {
        for (key, target) in [
            (
                "GATEWAY_OPENAI_FIRST_OUTPUT_TIMEOUT_SECONDS",
                &mut self.openai_first_output_timeout_seconds,
            ),
            (
                "GATEWAY_OPENAI_HIGH_EFFORT_FIRST_OUTPUT_TIMEOUT_SECONDS",
                &mut self.openai_high_effort_first_output_timeout_seconds,
            ),
            (
                "GATEWAY_RESPONSE_HEADER_TIMEOUT",
                &mut self.response_header_timeout,
            ),
            (
                "GATEWAY_IMAGE_STREAM_DATA_INTERVAL_TIMEOUT",
                &mut self.image_stream_data_interval_timeout,
            ),
            (
                "GATEWAY_IMAGE_STREAM_KEEPALIVE_INTERVAL",
                &mut self.image_stream_keepalive_interval,
            ),
            (
                "GATEWAY_IMAGE_NONSTREAM_KEEPALIVE_INTERVAL",
                &mut self.image_nonstream_keepalive_interval,
            ),
            (
                "GATEWAY_STREAM_DATA_INTERVAL_TIMEOUT",
                &mut self.stream_data_interval_timeout,
            ),
            (
                "GATEWAY_STREAM_KEEPALIVE_INTERVAL",
                &mut self.stream_keepalive_interval,
            ),
        ] {
            if let Some(raw) = get(key) {
                *target = raw.parse().with_context(|| format!("invalid {key}"))?
            }
        }
        anyhow::ensure!(
            self.image_stream_keepalive_interval == 0
                || (5..=60).contains(&self.image_stream_keepalive_interval),
            "gateway.image_stream_keepalive_interval must be 0 or between 5-60 seconds"
        );
        anyhow::ensure!(
            self.image_nonstream_keepalive_interval == 0
                || (5..=60).contains(&self.image_nonstream_keepalive_interval),
            "gateway.image_nonstream_keepalive_interval must be 0 or between 5-60 seconds"
        );
        anyhow::ensure!(
            self.image_stream_data_interval_timeout == 0
                || (60..=1800).contains(&self.image_stream_data_interval_timeout),
            "gateway.image_stream_data_interval_timeout must be 0 or between 60-1800 seconds"
        );
        anyhow::ensure!(
            self.stream_data_interval_timeout == 0
                || (30..=300).contains(&self.stream_data_interval_timeout),
            "gateway.stream_data_interval_timeout must be 0 or between 30-300 seconds"
        );
        anyhow::ensure!(
            self.stream_keepalive_interval == 0
                || (5..=30).contains(&self.stream_keepalive_interval),
            "gateway.stream_keepalive_interval must be 0 or between 5-30 seconds"
        );
        for (key, seconds, max) in [
            (
                "openai_first_output_timeout_seconds",
                self.openai_first_output_timeout_seconds,
                600,
            ),
            (
                "openai_high_effort_first_output_timeout_seconds",
                self.openai_high_effort_first_output_timeout_seconds,
                1800,
            ),
        ] {
            anyhow::ensure!(
                seconds == 0 || (30..=max).contains(&seconds),
                "gateway.{key} must be 0 or between 30-{max} seconds"
            );
        }
        Ok(())
    }
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct RateLimit {
    overload_cooldown_minutes: Option<i64>,
    oauth_401_cooldown_minutes: Option<i64>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Gemini {
    oauth: GeminiOAuth,
    quota: Quota,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub(crate) struct GeminiOAuth {
    pub client_id: String,
    pub client_secret: String,
    pub scopes: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Quota {
    tiers: Option<serde_json::Value>,
    policy: Option<String>,
}

#[derive(Default, Deserialize)]
struct CnProviders {
    balance_check_enabled: Option<bool>,
    #[serde(default, deserialize_with = "read_balance_threshold")]
    balance_threshold: Option<bigdecimal::BigDecimal>,
    balance_check_interval_minutes: Option<i64>,
}
fn parse_balance_threshold(raw: &str) -> Result<bigdecimal::BigDecimal> {
    let raw = raw.trim();
    anyhow::ensure!(
        raw.parse::<f64>().is_ok_and(f64::is_finite),
        "invalid gateway.cn_providers.balance_threshold"
    );
    raw.parse()
        .context("invalid gateway.cn_providers.balance_threshold")
}
fn read_balance_threshold<'de, D: serde::Deserializer<'de>>(
    input: D,
) -> std::result::Result<Option<bigdecimal::BigDecimal>, D::Error> {
    // Read the YAML scalar as written, so thresholds such as 0.1 compare exactly.
    Option::<String>::deserialize(input)?
        .as_deref()
        .map(parse_balance_threshold)
        .transpose()
        .map_err(serde::de::Error::custom)
}
#[derive(Default)]
pub(crate) struct Deployment {
    billing: Billing,
    pub user_message_queue: user_message_queue::Policy,
    pub gemini_oauth: GeminiOAuth,
    pub(crate) mcp_origins: Vec<String>,
    pub idempotency: idempotency::Config,
    pub group_usage_wake: tokio::sync::Notify,
    pub usage_cleanup_wake: tokio::sync::Notify,
    pub usage_cleanup: usage_cleanup::Config,
    pub dashboard_aggregation: Aggregation,
    pub simple_mode: bool,
    pub simple_mode_key_rate_limit_enabled: bool,
    pub openai_http2: OpenAiHttp2,
    pub image_task_queue: ImageTaskQueue,
    pub image_concurrency: ImageConcurrency,
    pub image_storage: crate::settings::object_storage::Image,
    timezone: Option<String>,
    concurrency_ping_seconds: Option<u64>,
    cn_providers: CnProviders,
    min_output_tokens: Option<i64>,
    pub grok_password_auth_enabled: bool,
    pub grok_free_quota: FreeQuota,
    pub grok_refresh: token_refresh::RefreshGate,
    pub pricing: crate::model_channels::PricingConfig,
    pub price_catalog: crate::model_channels::PricingRuntime,
    pub url_allowlist: UpstreamPolicy,
    pub openai_scheduler: scheduler_weights::StickyEscape,
    pub openai_gateway: openai_gateway::Policy,
    pub openai_ws: OpenAiWs,
    pub max_body_size: Option<usize>,
    pub text_max_body_size: Option<usize>,
    pub retry_after_max_seconds: Option<i64>,
    pub failover_on_400: bool,
    pub force_codex_cli: bool,
    pub ops: Ops,
    pub log: logging::Log,
    pub api_key_auth_cache: KeyAuth,
    max_account_switches: Option<i64>,
    max_account_switches_gemini: Option<i64>,
    max_same_account_retries_gemini: Option<u8>,
    antigravity_fallback_cooldown_minutes: Option<i64>,
    pub load_batch_enabled: Option<bool>,
    pub prefer_soonest_reset: bool,
    pub outbox_poll_interval_seconds: Option<std::num::NonZeroU32>,
    pub(crate) account_wait: slot_wait::Policies,
    pub stream_timing: StreamTiming,
    pub sse_limits: SseLimits,
    pub(crate) response_headers: ResponseHeaders,
    upstream_response_read_max_bytes: Option<i64>,
    log_upstream_error_body: Option<bool>,
    log_upstream_error_body_max_bytes: Option<i64>,
    overload_cooldown_minutes: Option<i64>,
    oauth_401_cooldown_minutes: Option<i64>,
    pub tiers: String,
    pub policy: String,
}

impl Deployment {
    pub(crate) fn concurrency_ping(&self) -> std::time::Duration {
        std::time::Duration::from_secs(self.concurrency_ping_seconds.unwrap_or(10))
    }
    pub(crate) fn cn_balance_schedule(
        &self,
    ) -> Option<(std::time::Duration, bigdecimal::BigDecimal)> {
        (self.cn_providers.balance_check_enabled != Some(false)).then(|| {
            (
                std::time::Duration::from_secs((self.cn_balance_cooldown_seconds() / 2) as u64),
                self.cn_providers
                    .balance_threshold
                    .clone()
                    .unwrap_or_else(|| bigdecimal::BigDecimal::new(5.into(), 1)),
            )
        })
    }
    pub(crate) fn cn_balance_cooldown_seconds(&self) -> i64 {
        self.cn_providers
            .balance_check_interval_minutes
            .filter(|n| *n > 0)
            .unwrap_or(10)
            .saturating_mul(120)
    }
    pub(crate) fn min_output_tokens(&self) -> u64 {
        self.min_output_tokens.filter(|v| *v >= 16).unwrap_or(128) as u64
    }

    pub(crate) fn ws_client_read_limit(&self) -> usize {
        self.openai_ws
            .client_read_limit_bytes
            .and_then(|v| usize::try_from(v).ok())
            .unwrap_or(64 * 1024 * 1024)
    }
    pub(crate) fn response_id_ttl(&self) -> std::time::Duration {
        std::time::Duration::from_secs(
            self.openai_ws
                .sticky_response_id_ttl_seconds
                .unwrap_or(3600),
        )
    }
    pub(crate) fn session_ttl(&self) -> std::time::Duration {
        std::time::Duration::from_secs(
            self.openai_ws
                .sticky_session_ttl_seconds
                .unwrap_or(self.openai_gateway.session_hours * 3600),
        )
    }
    pub(crate) fn antigravity_cooldown_seconds(&self) -> i64 {
        let positive = |key| {
            env_text(key)
                .and_then(|s| s.trim().parse::<i64>().ok())
                .filter(|n| *n > 0)
        };
        positive("GATEWAY_ANTIGRAVITY_FALLBACK_COOLDOWN_SECONDS")
            .or_else(|| {
                positive("GATEWAY_ANTIGRAVITY_FALLBACK_COOLDOWN_MINUTES")
                    .or(self.antigravity_fallback_cooldown_minutes)
                    .filter(|n| *n > 0)
                    .and_then(|n| n.checked_mul(60))
            })
            .unwrap_or(30)
    }
    pub(crate) fn gemini_retries(&self) -> u8 {
        self.max_same_account_retries_gemini.unwrap_or(4)
    }
    pub(crate) fn gemini_switches(&self) -> usize {
        self.max_account_switches_gemini
            .and_then(|n| usize::try_from(n).ok())
            .filter(|n| *n > 0)
            .unwrap_or(3)
    }
    pub(crate) fn max_account_switches(&self) -> usize {
        match self.max_account_switches.unwrap_or(10) {
            n if n > 0 => usize::try_from(n).unwrap_or(usize::MAX),
            _ => 3,
        }
    }

    pub(crate) fn upstream_diagnostic_bytes(&self) -> usize {
        if self.log_upstream_error_body == Some(false) {
            return 0;
        }
        self.log_upstream_error_body_max_bytes
            .and_then(|n| usize::try_from(n).ok())
            .filter(|&n| n > 0)
            .unwrap_or(2048)
    }
    pub(crate) fn response_read_limit(&self) -> usize {
        self.upstream_response_read_max_bytes
            .map(|n| usize::try_from(n).unwrap_or(usize::MAX))
            .unwrap_or(128 * 1024 * 1024)
    }
    pub(crate) fn oauth_401_minutes(&self) -> i64 {
        self.oauth_401_cooldown_minutes
            .filter(|n| *n > 0)
            .unwrap_or(10)
    }
    pub(crate) fn overload_minutes(&self) -> i64 {
        self.overload_cooldown_minutes
            .filter(|n| *n > 0)
            .unwrap_or(10)
    }
}

fn env_text(key: &str) -> Option<String> {
    env::var(key)
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}

fn choose_file(
    explicit: Option<PathBuf>,
    dirs: impl IntoIterator<Item = PathBuf>,
) -> Result<Option<File>> {
    if let Some(path) = explicit {
        return Ok(Some(
            File::open(path).context("cannot open explicit legacy configuration")?,
        ));
    }
    for dir in dirs {
        for name in ["config.yaml", "config.yml"] {
            match File::open(dir.join(name)) {
                Ok(file) => return Ok(Some(file)),
                Err(error) if error.kind() == ErrorKind::NotFound => {}
                Err(error) => return Err(error).context("cannot open legacy configuration"),
            }
        }
    }
    Ok(None)
}

fn parse(file: Option<File>, policy: Option<String>) -> Result<Deployment> {
    let mut document = match file {
        None => Document::default(),
        Some(file) => serde_yaml_ng::from_reader::<_, Option<Document>>(file)
            .map_err(|_| anyhow::anyhow!("invalid legacy YAML configuration"))?
            .unwrap_or_default(),
    };
    document.gateway.openai_gateway.validate()?;
    document.dashboard_aggregation.configure()?;
    document.usage_cleanup.configure()?;
    document.idempotency.configure()?;
    document.token_refresh.apply_env()?;
    let quota = document.gemini.quota;
    let mut pricing = document.pricing;
    pricing.proxy_url = document.update.proxy_url;
    pricing.allow_direct_on_error = document.security.proxy_fallback.allow_direct_on_error;
    Ok(Deployment {
        billing: document.billing,
        user_message_queue: document.gateway.user_message_queue.resolve()?,
        gemini_oauth: document.gemini.oauth,
        mcp_origins: env_text("CORS_ALLOWED_ORIGINS").map_or(document.cors.allowed_origins, |v| {
            v.split(',').map(|s| s.trim().to_owned()).collect()
        }),
        idempotency: document.idempotency,
        usage_cleanup_wake: Default::default(),
        group_usage_wake: Default::default(),
        usage_cleanup: document.usage_cleanup,
        dashboard_aggregation: document.dashboard_aggregation,
        simple_mode: env_text("RUN_MODE")
            .or(document.run_mode)
            .is_some_and(|mode| mode.trim().eq_ignore_ascii_case("simple")),
        simple_mode_key_rate_limit_enabled: document.simple_mode_key_rate_limit_enabled,
        openai_http2: document.gateway.openai_http2,
        image_task_queue: document.gateway.image_task_queue,
        image_concurrency: document.gateway.image_concurrency,
        concurrency_ping_seconds: document.concurrency.ping_interval,
        image_storage: document.image_storage,
        pricing,
        price_catalog: Default::default(),
        grok_password_auth_enabled: document
            .gateway
            .grok
            .password_enabled(env_text("GATEWAY_GROK_PASSWORD_AUTH_ENABLED").as_deref())?,
        grok_free_quota: document.gateway.grok.free_quota.resolve(env_text)?,
        grok_refresh: document.token_refresh.gate(),
        ops: document.ops,
        timezone: document.timezone,
        log: document.log,
        api_key_auth_cache: document.api_key_auth_cache,
        url_allowlist: document.security.url_allowlist,
        openai_scheduler: document.gateway.openai_scheduler,
        openai_gateway: document.gateway.openai_gateway,
        openai_ws: document.gateway.openai_ws,
        cn_providers: document.gateway.cn_providers,
        min_output_tokens: document.gateway.min_output_tokens,
        max_body_size: document.gateway.max_body_size,
        text_max_body_size: document.gateway.text_max_body_size,
        retry_after_max_seconds: document.gateway.retry_after_max_seconds,
        failover_on_400: document.gateway.failover_on_400,
        force_codex_cli: document.gateway.force_codex_cli,
        max_account_switches: document.gateway.max_account_switches,
        max_account_switches_gemini: document.gateway.max_account_switches_gemini,
        antigravity_fallback_cooldown_minutes: document
            .gateway
            .antigravity_fallback_cooldown_minutes,
        max_same_account_retries_gemini: document.gateway.max_same_account_retries_gemini,
        load_batch_enabled: document.gateway.scheduling.load_batch_enabled,
        prefer_soonest_reset: document.gateway.scheduling.prefer_soonest_reset,
        outbox_poll_interval_seconds: document.gateway.scheduling.outbox_poll_interval_seconds,
        account_wait: slot_wait::Policies::resolve(&document.gateway.scheduling, env_text)?,
        stream_timing: document.gateway.timing,
        sse_limits: document.gateway.sse_limits,
        response_headers: document.security.response_headers,
        upstream_response_read_max_bytes: document.gateway.upstream_response_read_max_bytes,
        log_upstream_error_body: document.gateway.log_upstream_error_body,
        log_upstream_error_body_max_bytes: document.gateway.log_upstream_error_body_max_bytes,
        overload_cooldown_minutes: document.rate_limit.overload_cooldown_minutes,
        oauth_401_cooldown_minutes: document.rate_limit.oauth_401_cooldown_minutes,
        tiers: quota
            .tiers
            .map(|tiers| serde_json::json!({"tiers":tiers}).to_string())
            .unwrap_or_default(),
        policy: policy.or(quota.policy).unwrap_or_default(),
    })
}

impl Store {
    pub fn minimum_balance_reserve(&self) -> Result<String> {
        let native = env::var_os("EASYAPI_MINIMUM_BALANCE_RESERVE")
            .map(|v| {
                v.into_string()
                    .map_err(|_| anyhow::anyhow!("invalid minimum balance reserve"))
            })
            .transpose()?;
        self.8
            .billing
            .reserve(native, env_text("BILLING_MINIMUM_BALANCE_RESERVE"))
    }

    pub fn cleanup_timezone(&self, default: chrono_tz::Tz) -> chrono_tz::Tz {
        if env::var_os("EASYAPI_TIMEZONE").is_some() {
            return default;
        }
        let tz = env_text("TZ");
        let configured = tz
            .clone()
            .or_else(|| env_text("TIMEZONE"))
            .or_else(|| self.8.timezone.clone());
        match configured.as_deref().map(str::trim) {
            None => default,
            Some(raw) => raw.parse().unwrap_or_else(|_| {
                if tz.is_some() {
                    return chrono_tz::UTC;
                }
                let local = std::fs::canonicalize("/etc/localtime").ok();
                local
                    .as_ref()
                    .and_then(|p| p.to_str())
                    .and_then(|s| s.split_once("/zoneinfo/"))
                    .and_then(|(_, name)| name.parse().ok())
                    .or_else(|| {
                        std::fs::read_to_string("/etc/timezone")
                            .ok()?
                            .trim()
                            .parse()
                            .ok()
                    })
                    .unwrap_or(chrono_tz::UTC)
            }),
        }
    }
    pub fn with_legacy_gemini_config(mut self) -> Result<Self> {
        let dirs = env_text("DATA_DIR").into_iter().map(PathBuf::from).chain(
            [
                "/app/data",
                ".",
                "./config",
                "/etc/easysub2api",
                "/etc/sub2api",
            ]
            .map(PathBuf::from),
        );
        let selected = choose_file(env_text("CONFIG_FILE").map(PathBuf::from), dirs)?;
        let mut config = parse(selected, None)?;
        if let Some(raw) = env_text("SIMPLE_MODE_KEY_RATE_LIMIT_ENABLED") {
            config.simple_mode_key_rate_limit_enabled =
                parse_switch(&raw, "simple_mode_key_rate_limit_enabled")?;
        }
        if let Some(raw) = env_text("GATEWAY_MIN_OUTPUT_TOKENS") {
            config.min_output_tokens =
                Some(raw.parse().context("invalid gateway.min_output_tokens")?);
        }
        anyhow::ensure!(
            config.min_output_tokens.is_none_or(|v| v == 0 || v >= 16),
            "gateway.min_output_tokens must be at least 16"
        );
        if let Some(raw) = env_text("GATEWAY_RETRY_AFTER_MAX_SECONDS") {
            config.retry_after_max_seconds = raw.parse().ok();
        }
        if let Some(raw) = env_text("GATEWAY_TEXT_MAX_BODY_SIZE") {
            config.text_max_body_size =
                Some(raw.parse().context("invalid gateway.text_max_body_size")?);
        }
        if let Some(raw) = env_text("GATEWAY_MAX_BODY_SIZE") {
            config.max_body_size = Some(raw.parse().context("invalid gateway.max_body_size")?);
        }
        anyhow::ensure!(
            config.max_body_size != Some(0),
            "gateway.max_body_size must be positive"
        );
        anyhow::ensure!(
            config
                .text_max_body_size
                .is_none_or(|v| v > 0 && v <= config.max_body_size.unwrap_or(256 << 20)),
            "gateway.text_max_body_size must be positive and no greater than gateway.max_body_size"
        );
        if let Some(raw) = env_text("GATEWAY_FORCE_CODEX_CLI") {
            config.force_codex_cli = parse_switch(&raw, "gateway.force_codex_cli")?;
        }
        if let Some(raw) = env_text("GATEWAY_FAILOVER_ON_400") {
            config.failover_on_400 = parse_switch(&raw, "gateway.failover_on_400")?;
        }
        if let Some(raw) = env_text("GATEWAY_MAX_SAME_ACCOUNT_RETRIES_GEMINI") {
            config.max_same_account_retries_gemini = Some(
                raw.parse()
                    .context("invalid gateway.max_same_account_retries_gemini")?,
            );
        }
        anyhow::ensure!(
            config.gemini_retries() <= 10,
            "gateway.max_same_account_retries_gemini must be between 0-10"
        );
        if let Some(raw) = env_text("GATEWAY_MAX_ACCOUNT_SWITCHES_GEMINI") {
            config.max_account_switches_gemini = Some(
                raw.parse()
                    .context("invalid gateway.max_account_switches_gemini")?,
            );
        }
        if let Some(raw) = env_text("GATEWAY_MAX_ACCOUNT_SWITCHES") {
            config.max_account_switches = Some(
                raw.parse()
                    .context("invalid gateway.max_account_switches")?,
            );
        }
        config.api_key_auth_cache.apply_env(env_text)?;
        config.log.configure(env_text)?;
        if let Some(raw) = env_text("OPS_CLEANUP_SYSTEM_LOG_RETENTION_DAYS") {
            config.ops.cleanup.system_log_retention_days =
                Some(raw.parse().context("invalid system log retention")?);
        }
        if let Some(raw) = env_text("OPS_ENABLED") {
            config.ops.enabled = Some(parse_switch(&raw, "ops.enabled")?);
        }
        if let Some(raw) = env_text("OPS_USE_PREAGGREGATED_TABLES") {
            config.ops.use_preaggregated_tables =
                Some(parse_switch(&raw, "ops.use_preaggregated_tables")?);
        }
        if let Some(raw) = env_text("OPS_AGGREGATION_ENABLED") {
            config.ops.aggregation.enabled = Some(parse_switch(&raw, "ops.aggregation.enabled")?);
        }
        if let Some(raw) = env_text("OPS_CLEANUP_ENABLED") {
            config.ops.cleanup.enabled = Some(parse_switch(&raw, "ops.cleanup.enabled")?);
        }
        let cleanup = &mut config.ops.cleanup;
        if let Some(raw) = env_text("OPS_CLEANUP_SCHEDULE") {
            cleanup.schedule = Some(raw);
        }
        for (name, target) in [
            (
                "OPS_CLEANUP_ERROR_LOG_RETENTION_DAYS",
                &mut cleanup.error_log_retention_days,
            ),
            (
                "OPS_CLEANUP_MINUTE_METRICS_RETENTION_DAYS",
                &mut cleanup.minute_metrics_retention_days,
            ),
            (
                "OPS_CLEANUP_HOURLY_METRICS_RETENTION_DAYS",
                &mut cleanup.hourly_metrics_retention_days,
            ),
        ] {
            if let Some(raw) = env_text(name) {
                *target = Some(raw.parse().context("invalid ops cleanup retention")?);
            }
            anyhow::ensure!(
                target.is_none_or(|n| n >= 0),
                "negative ops cleanup retention"
            );
        }
        anyhow::ensure!(
            cleanup.enabled == Some(false)
                || cleanup.system_log_retention_days.is_none_or(|n| n > 0),
            "invalid system log retention"
        );
        anyhow::ensure!(
            cleanup.enabled == Some(false)
                || cleanup
                    .schedule
                    .as_deref()
                    .is_none_or(|v| !v.trim().is_empty()),
            "ops.cleanup.schedule is required when enabled"
        );
        config.image_concurrency.configure(env_text)?;
        config.image_task_queue.configure(env_text)?;
        config.openai_http2.configure(env_text)?;
        config.openai_ws.configure(env_text)?;
        config.openai_scheduler.configure(env_text)?;
        config.image_storage.apply_env(env_text)?;
        config.pricing.apply_env()?;
        config.url_allowlist.apply_env()?;
        config.response_headers.apply_env(env_text)?;
        config.stream_timing.configure(env_text)?;
        config.sse_limits.configure(env_text)?;
        if let Some(value) = env_text("CONCURRENCY_PING_INTERVAL") {
            config.concurrency_ping_seconds =
                Some(value.parse().context("invalid concurrency.ping_interval")?);
        }
        anyhow::ensure!(
            matches!(config.concurrency_ping().as_secs(), 0 | 5..=30),
            "concurrency.ping_interval must be zero or 5–30"
        );
        if let Some(value) = env_text("GATEWAY_SCHEDULING_OUTBOX_POLL_INTERVAL_SECONDS") {
            config.outbox_poll_interval_seconds = Some(
                value
                    .parse()
                    .context("invalid gateway.scheduling.outbox_poll_interval_seconds")?,
            );
        }
        if let Some(value) = env_text("GATEWAY_SCHEDULING_LOAD_BATCH_ENABLED") {
            config.load_batch_enabled = Some(parse_switch(
                &value,
                "gateway.scheduling.load_batch_enabled",
            )?);
        }
        if let Some(value) = env_text("GATEWAY_SCHEDULING_PREFER_SOONEST_RESET") {
            config.prefer_soonest_reset =
                parse_switch(&value, "gateway.scheduling.prefer_soonest_reset")?;
        }
        if let Some(value) = env_text("GATEWAY_LOG_UPSTREAM_ERROR_BODY") {
            config.log_upstream_error_body =
                Some(parse_switch(&value, "gateway.log_upstream_error_body")?);
        }
        if let Some(value) = env_text("GATEWAY_LOG_UPSTREAM_ERROR_BODY_MAX_BYTES") {
            config.log_upstream_error_body_max_bytes = Some(
                value
                    .parse()
                    .context("invalid gateway.log_upstream_error_body_max_bytes")?,
            );
        }
        if let Some(value) = env_text("GATEWAY_UPSTREAM_RESPONSE_READ_MAX_BYTES") {
            config.upstream_response_read_max_bytes = Some(
                value
                    .parse()
                    .context("invalid upstream response read limit")?,
            );
        }
        anyhow::ensure!(
            config
                .upstream_response_read_max_bytes
                .is_none_or(|n| n > 0),
            "gateway.upstream_response_read_max_bytes must be positive"
        );
        if let Some(value) = env_text("RATE_LIMIT_OAUTH_401_COOLDOWN_MINUTES") {
            config.oauth_401_cooldown_minutes = Some(
                value
                    .parse()
                    .context("invalid OAuth 401 cooldown minutes")?,
            );
        }
        if let Some(value) = env_text("RATE_LIMIT_OVERLOAD_COOLDOWN_MINUTES") {
            config.overload_cooldown_minutes =
                Some(value.parse().context("invalid overload cooldown minutes")?);
        }
        self.8 = config.into();
        Ok(self)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn migrated_balance_reserve_preserves_the_wallet_boundary() {
        let doc: super::Document =
            serde_yaml_ng::from_str("billing:\n  minimum_balance_reserve: 0.100000000000000001\n")
                .unwrap();
        assert_eq!(doc.billing.reserve(None, None).unwrap(), "0.10000001");
        assert_eq!(
            doc.billing.reserve(None, Some("1e-14".into())).unwrap(),
            "0.00000001"
        );
        assert_eq!(doc.billing.reserve(None, Some("0".into())).unwrap(), "0");
        assert!(doc.billing.reserve(None, Some("-0.01".into())).is_err());
        assert_eq!(
            doc.billing
                .reserve(Some("0.25".into()), Some("0.5".into()))
                .unwrap(),
            "0.25"
        );
        assert_eq!(
            super::Billing::default().reserve(None, None).unwrap(),
            "0.00000100"
        );
    }

    #[test]
    fn gemini_oauth_reads_nested_legacy_client_settings() {
        let document: super::Document = serde_yaml_ng::from_str(
            "gemini:\n  oauth:\n    client_id: studio-fixture\n    client_secret: fixture-only\n    scopes: email,profile",
        ).unwrap();
        let client = document.gemini.oauth;
        assert_eq!(client.client_id, "studio-fixture");
        assert!(client.client_secret == "fixture-only");
        assert_eq!(client.scopes, "email,profile");
    }

    #[test]
    fn grok_password_capability_uses_deployment_precedence() {
        for (yaml, enabled) in [
            ("{}", false),
            ("password_auth_enabled: true", true),
            ("password_auth_enabled: 'false'", false),
            ("password_auth_enabled: 1", true),
        ] {
            let config: super::Grok = serde_yaml_ng::from_str(yaml).unwrap();
            assert_eq!(config.password_enabled(None).unwrap(), enabled);
            assert!(config.password_enabled(Some("1")).unwrap());
            assert!(!config.password_enabled(Some("false")).unwrap());
            assert!(config.password_enabled(Some("invalid")).is_err());
        }
    }

    #[test]
    fn provider_balance_clock_and_decimal_threshold_follow_legacy_config() {
        let provider: CnProviders = serde_yaml_ng::from_str(
            "balance_threshold: 0.10000000000000001\nbalance_check_interval_minutes: 3",
        )
        .unwrap();
        let mut deployment = Deployment {
            cn_providers: provider,
            ..Default::default()
        };
        let (period, threshold) = deployment.cn_balance_schedule().unwrap();
        assert_eq!(period.as_secs(), 180);
        assert_eq!(threshold.to_string(), "0.10000000000000001");
        assert_eq!(deployment.cn_balance_cooldown_seconds(), 360);
        deployment.cn_providers.balance_check_enabled = Some(false);
        assert!(deployment.cn_balance_schedule().is_none());
    }

    #[test]
    fn sse_limits_follow_yaml_environment_and_zero_fallbacks() {
        use super::{Deployment, parse};
        let limits = Deployment::default().sse_limits;
        assert_eq!(
            (
                limits.line(),
                limits.event(),
                limits.lines(),
                limits.queue()
            ),
            (500 << 20, 500 << 20, 4096, 8 << 20)
        );
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.yaml");
        std::fs::write(&path,"gateway:\n  max_line_size: 1048576\n  sse_event_max_bytes: 1234\n  sse_event_max_lines: 12\n  sse_queue_max_bytes: 64\n").unwrap();
        let mut cfg = parse(Some(std::fs::File::open(path).unwrap()), None).unwrap();
        let s = &mut cfg.sse_limits;
        s.configure(|_| None).unwrap();
        assert_eq!(
            (s.line(), s.event(), s.lines(), s.queue()),
            (1 << 20, 1234, 12, 64)
        );
        s.configure(|key| match key {
            "GATEWAY_MAX_LINE_SIZE" => Some("2097152".into()),
            "GATEWAY_SSE_EVENT_MAX_BYTES"
            | "GATEWAY_SSE_EVENT_MAX_LINES"
            | "GATEWAY_SSE_QUEUE_MAX_BYTES" => Some("0".into()),
            _ => None,
        })
        .unwrap();
        assert_eq!(
            (s.line(), s.event(), s.lines(), s.queue()),
            (2 << 20, 2 << 20, 4096, 8 << 20)
        );
        for (key, raw) in [
            ("GATEWAY_MAX_LINE_SIZE", "1024"),
            ("GATEWAY_SSE_EVENT_MAX_BYTES", "-1"),
            ("GATEWAY_SSE_EVENT_MAX_LINES", "-1"),
            ("GATEWAY_SSE_QUEUE_MAX_BYTES", "bad"),
        ] {
            let mut invalid = limits;
            assert!(
                invalid
                    .configure(|k| (k == key).then(|| raw.into()))
                    .is_err()
            );
        }
    }

    #[test]
    fn manifest_switch_budget_follows_deployment_and_handler_defaults() {
        let mut config = super::Deployment::default();
        assert_eq!(config.max_account_switches(), 10);
        for (stored, expected) in [(0, 3), (-1, 3), (1, 1), (20, 20)] {
            config.max_account_switches = Some(stored);
            assert_eq!(config.max_account_switches(), expected);
        }
    }

    use super::*;
    #[test]
    fn stream_timing_uses_upstream_defaults_env_overrides_and_bounds() {
        let defaults = StreamTiming::default();
        assert_eq!(
            (
                defaults.response_header_timeout,
                defaults.stream_data_interval_timeout,
                defaults.stream_keepalive_interval
            ),
            (600, 180, 10)
        );
        let mut timing: StreamTiming = serde_yaml_ng::from_str(
            "stream_data_interval_timeout: 300\nstream_keepalive_interval: 5",
        )
        .unwrap();
        timing
            .configure(|key| (key == "GATEWAY_STREAM_DATA_INTERVAL_TIMEOUT").then(|| "0".into()))
            .unwrap();
        assert_eq!(timing.stream_data_interval_timeout, 0);
        assert_eq!(timing.stream_keepalive_interval, 5);
        assert_eq!(defaults.image_nonstream_keepalive_interval, 0);
        let image_timing: StreamTiming =
            serde_yaml_ng::from_str("image_nonstream_keepalive_interval: 15").unwrap();
        assert_eq!(image_timing.image_nonstream_keepalive_interval, 15);
        for (seconds, valid) in [
            ("0", true),
            ("5", true),
            ("60", true),
            ("4", false),
            ("61", false),
            ("-1", false),
        ] {
            let mut timing = image_timing;
            let result = timing.configure(|key| {
                (key == "GATEWAY_IMAGE_NONSTREAM_KEEPALIVE_INTERVAL").then(|| seconds.into())
            });
            assert_eq!(result.is_ok(), valid);
            if valid {
                assert_eq!(
                    timing.image_nonstream_keepalive_interval.to_string(),
                    seconds
                );
            }
        }
        for (idle, ping, valid) in [
            (30, 30, true),
            (0, 0, true),
            (29, 5, false),
            (301, 10, false),
            (180, 31, false),
            (180, 4, false),
        ] {
            timing.stream_data_interval_timeout = idle;
            timing.stream_keepalive_interval = ping;
            assert_eq!(timing.configure(|_| None).is_ok(), valid);
        }
    }
    #[test]
    fn first_output_timeout_respects_effort_and_requires_a_base_deadline() {
        let mut settings: StreamTiming =
            serde_yaml_ng::from_str("openai_high_effort_first_output_timeout_seconds: 300")
                .unwrap();
        assert_eq!(settings.first_output(Some("high")), None);
        settings
            .configure(|k| {
                (k == "GATEWAY_OPENAI_FIRST_OUTPUT_TIMEOUT_SECONDS").then(|| "30".into())
            })
            .unwrap();
        assert_eq!(
            settings.first_output(Some("xhigh")),
            Some(std::time::Duration::from_secs(300))
        );
        assert_eq!(
            settings.first_output(None),
            Some(std::time::Duration::from_secs(30))
        );
        settings.openai_high_effort_first_output_timeout_seconds = 0;
        assert_eq!(
            settings.first_output(Some("max")),
            settings.first_output(None)
        );
        for (base, high, ok) in [
            (29, 0, false),
            (600, 1800, true),
            (601, 30, false),
            (30, 29, false),
            (30, 1801, false),
        ] {
            settings.openai_first_output_timeout_seconds = base;
            settings.openai_high_effort_first_output_timeout_seconds = high;
            assert_eq!(settings.configure(|_| None).is_ok(), ok);
        }
    }
    #[test]
    fn legacy_header_config_controls_count_reply() {
        use crate::accounts::dispatch::passthrough::response_headers;
        use axum::http::HeaderMap;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.yaml");
        std::fs::write(&path,"security:\n  response_headers:\n    additional_allowed: ['  X-Fixture ', connection]\n    force_remove: [x-request-id, content-type]\n").unwrap();
        let mut config = parse(Some(File::open(path).unwrap()), None).unwrap();
        let mut upstream = HeaderMap::new();
        upstream.append("x-fixture", "a".parse().unwrap());
        upstream.append("x-fixture", "b".parse().unwrap());
        upstream.insert("connection", "close".parse().unwrap());
        upstream.insert("x-request-id", "fixture".parse().unwrap());
        upstream.insert(
            "content-type",
            "application/vnd.fixture+json".parse().unwrap(),
        );
        let filtered = response_headers(&upstream, &config.response_headers);
        assert_eq!(filtered.get_all("x-fixture").iter().count(), 2);
        assert!(!filtered.contains_key("connection"));
        assert!(!filtered.contains_key("x-request-id"));
        assert_eq!(filtered["content-type"], "application/vnd.fixture+json");
        config
            .response_headers
            .apply_env(|key| match key {
                "SECURITY_RESPONSE_HEADERS_FORCE_REMOVE" => Some("x-fixture, x-request-id".into()),
                _ => None,
            })
            .unwrap();
        assert!(!response_headers(&upstream, &config.response_headers).contains_key("x-fixture"));
        config
            .response_headers
            .apply_env(|key| (key == "SECURITY_RESPONSE_HEADERS_ENABLED").then(|| "false".into()))
            .unwrap();
        let defaults = response_headers(&upstream, &config.response_headers);
        assert!(defaults.contains_key("x-request-id"));
        assert!(!defaults.contains_key("x-fixture"));
    }
    #[test]
    fn count_response_limit_defaults_to_128_mib_and_reads_yaml() {
        assert_eq!(
            parse(None, None).unwrap().response_read_limit(),
            128 * 1024 * 1024
        );
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.yml");
        std::fs::write(&path, "gateway: { upstream_response_read_max_bytes: 1234 }").unwrap();
        let file = || Some(File::open(&path).unwrap());
        assert_eq!(parse(file(), None).unwrap().response_read_limit(), 1234);
    }
    #[test]
    fn directory_priority_and_environment_override_keep_file_tiers() {
        let first = tempfile::tempdir().unwrap();
        let second = tempfile::tempdir().unwrap();
        let dirs = [first.path().to_owned(), second.path().to_owned()];
        std::fs::write(first.path().join("config.yml"), "gemini:\n  quota:\n    tiers:\n      AI_PREMIUM: {pro_rpd: 17}\n    policy: |\n      file\n").unwrap();
        let other = second.path().join("config.yaml");
        std::fs::write(&other, "gemini: {quota: {policy: other}}").unwrap();
        let read = || choose_file(None, dirs.clone()).unwrap();
        assert_eq!(parse(read(), None).unwrap().policy.trim(), "file");
        let overridden = parse(read(), Some("environment".into())).unwrap();
        assert_eq!(overridden.policy, "environment");
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&overridden.tiers).unwrap()["tiers"]["AI_PREMIUM"]
                ["pro_rpd"],
            17
        );
        assert_eq!(
            parse(choose_file(Some(other), dirs.clone()).unwrap(), None)
                .unwrap()
                .policy,
            "other"
        );
        assert!(choose_file(Some(first.path().join("missing")), dirs).is_err());
    }
}
