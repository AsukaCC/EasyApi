use anyhow::{Context, Result};
use serde::Deserialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WsMode {
    Off,
    Pool,
    Dedicated,
    Passthrough,
    HttpBridge,
}

impl WsMode {
    fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "off" => Some(Self::Off),
            "ctx_pool" | "shared" => Some(Self::Pool),
            "dedicated" => Some(Self::Dedicated),
            "passthrough" => Some(Self::Passthrough),
            "http_bridge" => Some(Self::HttpBridge),
            _ => None,
        }
    }
}

#[derive(Deserialize)]
#[serde(default)]
pub(crate) struct OpenAiWs {
    pub client_first_message_timeout_seconds: u64,
    pub ingress_inter_turn_idle_timeout_seconds: u64,
    pub scheduler_score_weights: super::scheduler_weights::SchedulerWeights,
    pub lb_top_k: usize,
    pub max_total_conns: usize,
    pub min_idle_per_account: usize,
    pub max_idle_per_account: usize,
    pub pool_target_utilization: f64,
    pub prewarm_cooldown_ms: u64,
    pub queue_limit_per_conn: usize,
    max_conns_per_account: usize,
    dynamic_max_conns_by_account_concurrency_enabled: bool,
    apikey_max_conns_factor: f64,
    oauth_max_conns_factor: f64,
    pub dial_timeout_seconds: u64,
    pub read_timeout_seconds: u64,
    pub write_timeout_seconds: u64,
    pub max_ingress_connections_per_api_key: Option<usize>,
    pub(super) client_read_limit_bytes: Option<i64>,
    pub(super) sticky_session_ttl_seconds: Option<u64>,
    pub(super) sticky_response_id_ttl_seconds: Option<u64>,
    enabled: bool,
    force_http: bool,
    apikey_enabled: bool,
    oauth_enabled: bool,
    responses_websockets_v2: bool,
    mode_router_v2_enabled: bool,
    ingress_mode_default: String,
    http_bridge_enabled: bool,
    http_bridge_threshold_bytes: usize,
}

impl Default for OpenAiWs {
    fn default() -> Self {
        Self {
            client_first_message_timeout_seconds: 30,
            ingress_inter_turn_idle_timeout_seconds: 300,
            scheduler_score_weights: Default::default(),
            lb_top_k: 7,
            max_total_conns: 512,
            min_idle_per_account: 4,
            max_idle_per_account: 12,
            pool_target_utilization: 0.7,
            prewarm_cooldown_ms: 300,
            queue_limit_per_conn: 64,
            max_conns_per_account: 128,
            dynamic_max_conns_by_account_concurrency_enabled: true,
            apikey_max_conns_factor: 5.0,
            oauth_max_conns_factor: 5.0,
            dial_timeout_seconds: 10,
            read_timeout_seconds: 900,
            write_timeout_seconds: 120,
            max_ingress_connections_per_api_key: None,
            client_read_limit_bytes: None,
            sticky_session_ttl_seconds: None,
            sticky_response_id_ttl_seconds: None,
            enabled: true,
            force_http: false,
            apikey_enabled: true,
            oauth_enabled: true,
            responses_websockets_v2: true,
            mode_router_v2_enabled: false,
            ingress_mode_default: "ctx_pool".into(),
            http_bridge_enabled: true,
            http_bridge_threshold_bytes: 15 * 1024 * 1024,
        }
    }
}

impl OpenAiWs {
    pub(super) fn configure(&mut self, env: impl Fn(&str) -> Option<String>) -> Result<()> {
        self.scheduler_score_weights.configure(&env)?;
        for (key, seconds) in [
            (
                "GATEWAY_OPENAI_WS_CLIENT_FIRST_MESSAGE_TIMEOUT_SECONDS",
                &mut self.client_first_message_timeout_seconds,
            ),
            (
                "GATEWAY_OPENAI_WS_INGRESS_INTER_TURN_IDLE_TIMEOUT_SECONDS",
                &mut self.ingress_inter_turn_idle_timeout_seconds,
            ),
            (
                "GATEWAY_OPENAI_WS_DIAL_TIMEOUT_SECONDS",
                &mut self.dial_timeout_seconds,
            ),
            (
                "GATEWAY_OPENAI_WS_READ_TIMEOUT_SECONDS",
                &mut self.read_timeout_seconds,
            ),
            (
                "GATEWAY_OPENAI_WS_WRITE_TIMEOUT_SECONDS",
                &mut self.write_timeout_seconds,
            ),
        ] {
            if let Some(raw) = env(key) {
                *seconds = raw.parse().with_context(|| format!("invalid {key}"))?;
            }
        }
        anyhow::ensure!(
            self.client_first_message_timeout_seconds > 0,
            "gateway.openai_ws.client_first_message_timeout_seconds must be positive"
        );
        anyhow::ensure!(
            self.dial_timeout_seconds > 0,
            "gateway.openai_ws.dial_timeout_seconds must be positive"
        );
        anyhow::ensure!(
            self.read_timeout_seconds > 0,
            "gateway.openai_ws.read_timeout_seconds must be positive"
        );
        anyhow::ensure!(
            self.write_timeout_seconds > 0,
            "gateway.openai_ws.write_timeout_seconds must be positive"
        );
        for (key, cap) in [
            ("GATEWAY_OPENAI_WS_LB_TOP_K", &mut self.lb_top_k),
            (
                "GATEWAY_OPENAI_WS_QUEUE_LIMIT_PER_CONN",
                &mut self.queue_limit_per_conn,
            ),
            (
                "GATEWAY_OPENAI_WS_MAX_TOTAL_CONNS",
                &mut self.max_total_conns,
            ),
            (
                "GATEWAY_OPENAI_WS_MAX_CONNS_PER_ACCOUNT",
                &mut self.max_conns_per_account,
            ),
        ] {
            if let Some(raw) = env(key) {
                *cap = raw.parse().with_context(|| format!("invalid {key}"))?;
            }
            anyhow::ensure!(*cap > 0, "{key} must be positive");
        }
        if let Some(raw) = env("GATEWAY_OPENAI_WS_MIN_IDLE_PER_ACCOUNT") {
            self.min_idle_per_account = raw
                .parse()
                .context("invalid gateway.openai_ws.min_idle_per_account")?;
        }
        if let Some(raw) = env("GATEWAY_OPENAI_WS_POOL_TARGET_UTILIZATION") {
            self.pool_target_utilization = raw
                .parse()
                .context("invalid gateway.openai_ws.pool_target_utilization")?;
        }
        if let Some(raw) = env("GATEWAY_OPENAI_WS_PREWARM_COOLDOWN_MS") {
            self.prewarm_cooldown_ms = raw
                .parse()
                .context("invalid gateway.openai_ws.prewarm_cooldown_ms")?;
        }
        anyhow::ensure!(
            self.pool_target_utilization > 0.0 && self.pool_target_utilization <= 1.0,
            "gateway.openai_ws.pool_target_utilization must be within (0,1]"
        );
        if let Some(raw) = env("GATEWAY_OPENAI_WS_MAX_IDLE_PER_ACCOUNT") {
            self.max_idle_per_account = raw
                .parse()
                .context("invalid gateway.openai_ws.max_idle_per_account")?;
        }
        anyhow::ensure!(
            self.max_idle_per_account <= self.max_conns_per_account,
            "gateway.openai_ws.max_idle_per_account must be <= max_conns_per_account"
        );
        anyhow::ensure!(
            self.min_idle_per_account <= self.max_idle_per_account,
            "gateway.openai_ws.min_idle_per_account must be <= max_idle_per_account"
        );
        for (key, factor) in [
            (
                "GATEWAY_OPENAI_WS_APIKEY_MAX_CONNS_FACTOR",
                &mut self.apikey_max_conns_factor,
            ),
            (
                "GATEWAY_OPENAI_WS_OAUTH_MAX_CONNS_FACTOR",
                &mut self.oauth_max_conns_factor,
            ),
        ] {
            if let Some(raw) = env(key) {
                *factor = raw.parse().with_context(|| format!("invalid {key}"))?;
            }
            anyhow::ensure!(
                factor.is_finite() && *factor > 0.0,
                "{key} must be finite and positive"
            );
        }
        if let Some(raw) = env("GATEWAY_OPENAI_WS_MAX_INGRESS_CONNECTIONS_PER_API_KEY") {
            self.max_ingress_connections_per_api_key = Some(
                raw.parse()
                    .context("invalid gateway.openai_ws.max_ingress_connections_per_api_key")?,
            );
        }
        if let Some(raw) = env("GATEWAY_OPENAI_WS_CLIENT_READ_LIMIT_BYTES") {
            self.client_read_limit_bytes = Some(
                raw.parse()
                    .context("invalid gateway.openai_ws.client_read_limit_bytes")?,
            );
        }
        anyhow::ensure!(
            self.client_read_limit_bytes
                .is_none_or(|n| n > 0 && usize::try_from(n).is_ok()),
            "gateway.openai_ws.client_read_limit_bytes must be positive and addressable"
        );
        if let Some(raw) = env("GATEWAY_OPENAI_WS_STICKY_RESPONSE_ID_TTL_SECONDS") {
            self.sticky_response_id_ttl_seconds = Some(
                raw.parse()
                    .context("invalid gateway.openai_ws.sticky_response_id_ttl_seconds")?,
            );
        }
        anyhow::ensure!(
            self.sticky_response_id_ttl_seconds != Some(0),
            "gateway.openai_ws.sticky_response_id_ttl_seconds must be positive"
        );
        if let Some(raw) = env("GATEWAY_OPENAI_WS_STICKY_SESSION_TTL_SECONDS") {
            self.sticky_session_ttl_seconds = Some(
                raw.parse()
                    .context("invalid gateway.openai_ws.sticky_session_ttl_seconds")?,
            );
        }
        anyhow::ensure!(
            self.sticky_session_ttl_seconds != Some(0),
            "gateway.openai_ws.sticky_session_ttl_seconds must be positive"
        );
        for (key, switch) in [
            (
                "GATEWAY_OPENAI_WS_DYNAMIC_MAX_CONNS_BY_ACCOUNT_CONCURRENCY_ENABLED",
                &mut self.dynamic_max_conns_by_account_concurrency_enabled,
            ),
            (
                "GATEWAY_OPENAI_WS_HTTP_BRIDGE_ENABLED",
                &mut self.http_bridge_enabled,
            ),
            ("GATEWAY_OPENAI_WS_ENABLED", &mut self.enabled),
            ("GATEWAY_OPENAI_WS_FORCE_HTTP", &mut self.force_http),
            ("GATEWAY_OPENAI_WS_APIKEY_ENABLED", &mut self.apikey_enabled),
            ("GATEWAY_OPENAI_WS_OAUTH_ENABLED", &mut self.oauth_enabled),
            (
                "GATEWAY_OPENAI_WS_RESPONSES_WEBSOCKETS_V2",
                &mut self.responses_websockets_v2,
            ),
            (
                "GATEWAY_OPENAI_WS_MODE_ROUTER_V2_ENABLED",
                &mut self.mode_router_v2_enabled,
            ),
        ] {
            if let Some(raw) = env(key) {
                *switch = super::parse_switch(&raw, key)?;
            }
        }
        if let Some(raw) = env("GATEWAY_OPENAI_WS_HTTP_BRIDGE_THRESHOLD_BYTES") {
            self.http_bridge_threshold_bytes = raw
                .parse()
                .context("invalid gateway.openai_ws.http_bridge_threshold_bytes")?;
        }
        anyhow::ensure!(
            !self.http_bridge_enabled || self.http_bridge_threshold_bytes > 0,
            "gateway.openai_ws.http_bridge_threshold_bytes must be positive when HTTP bridge is enabled"
        );
        if let Some(raw) = env("GATEWAY_OPENAI_WS_INGRESS_MODE_DEFAULT") {
            self.ingress_mode_default = raw;
        }
        let mode = self.ingress_mode_default.trim().to_ascii_lowercase();
        self.ingress_mode_default = match mode.as_str() {
            "" | "shared" | "dedicated" => "ctx_pool".into(),
            "off" | "ctx_pool" | "passthrough" | "http_bridge" => mode,
            _ => anyhow::bail!("invalid gateway.openai_ws.ingress_mode_default"),
        };
        Ok(())
    }

    pub(crate) fn account_capacity(&self, concurrency: i64, oauth: bool) -> usize {
        if self.mode_router_v2_enabled && concurrency <= 0 {
            return 0;
        }
        if concurrency <= 0 || !self.dynamic_max_conns_by_account_concurrency_enabled {
            return self.max_conns_per_account;
        }
        let factor = if oauth {
            self.oauth_max_conns_factor
        } else {
            self.apikey_max_conns_factor
        };
        let scaled = (concurrency as f64 * factor).ceil() as usize;
        scaled.clamp(1, self.max_conns_per_account)
    }

    pub(crate) fn auto_bridge_threshold(&self) -> Option<usize> {
        self.http_bridge_enabled
            .then_some(self.http_bridge_threshold_bytes)
    }

    pub(crate) fn ingress_mode(
        &self,
        mode: Option<&str>,
        enabled: Option<bool>,
        concurrency: i64,
        oauth: bool,
    ) -> WsMode {
        let legacy = |flag| if flag { WsMode::Pool } else { WsMode::Off };
        let selected = if self.mode_router_v2_enabled {
            mode.and_then(WsMode::parse)
                .or_else(|| enabled.map(legacy))
                .or_else(|| WsMode::parse(&self.ingress_mode_default))
                .unwrap_or(WsMode::Pool)
        } else {
            legacy(enabled.unwrap_or(false))
        };
        if selected == WsMode::HttpBridge {
            return selected;
        }
        let type_enabled = if oauth {
            self.oauth_enabled
        } else {
            self.apikey_enabled
        };
        if !self.enabled
            || self.force_http
            || !type_enabled
            || !self.responses_websockets_v2
            || self.mode_router_v2_enabled && concurrency <= 0
        {
            WsMode::Off
        } else {
            selected
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connection_capacity_uses_deployment_limits_and_keeps_legacy_unlimited_accounts() {
        let mut cfg: OpenAiWs = serde_yaml_ng::from_str(
            "max_total_conns: 71\nmax_conns_per_account: 19\napikey_max_conns_factor: 1.25",
        )
        .unwrap();
        cfg.configure(|key| (key == "GATEWAY_OPENAI_WS_MAX_TOTAL_CONNS").then(|| "73".into()))
            .unwrap();
        assert_eq!(cfg.max_total_conns, 73);
        assert_eq!(cfg.account_capacity(2, false), 3);
        assert_eq!(cfg.account_capacity(2, true), 10);
        cfg.configure(|key| {
            (key == "GATEWAY_OPENAI_WS_OAUTH_MAX_CONNS_FACTOR").then(|| "2.25".into())
        })
        .unwrap();
        assert_eq!(cfg.account_capacity(2, true), 5);
        assert_eq!(cfg.account_capacity(100, false), 19);
        assert_eq!(cfg.account_capacity(0, false), 19);
        cfg.configure(|key| match key {
            "GATEWAY_OPENAI_WS_DYNAMIC_MAX_CONNS_BY_ACCOUNT_CONCURRENCY_ENABLED" => {
                Some("false".into())
            }
            "GATEWAY_OPENAI_WS_MODE_ROUTER_V2_ENABLED" => Some("true".into()),
            _ => None,
        })
        .unwrap();
        assert_eq!(cfg.account_capacity(1, false), 19);
        assert_eq!(cfg.account_capacity(0, false), 0);
        assert!(
            cfg.configure(
                |key| (key == "GATEWAY_OPENAI_WS_APIKEY_MAX_CONNS_FACTOR").then(|| "NaN".into())
            )
            .is_err()
        );
    }

    #[test]
    fn legacy_enable_and_mode_router_follow_distinct_account_settings() {
        let legacy = OpenAiWs::default();
        assert_eq!(
            legacy.ingress_mode(Some("off"), Some(true), 0, false),
            WsMode::Pool
        );
        assert_eq!(
            legacy.ingress_mode(Some("ctx_pool"), None, 4, false),
            WsMode::Off
        );
        let mut routed = OpenAiWs::default();
        routed
            .configure(|key| match key {
                "GATEWAY_OPENAI_WS_MODE_ROUTER_V2_ENABLED" => Some("true".into()),
                "GATEWAY_OPENAI_WS_INGRESS_MODE_DEFAULT" => Some("off".into()),
                _ => None,
            })
            .unwrap();
        assert_eq!(routed.ingress_mode(None, None, 2, false), WsMode::Off);
        assert_eq!(
            routed.ingress_mode(Some(" passthrough "), Some(false), 2, true),
            WsMode::Passthrough
        );
        assert_eq!(
            routed.ingress_mode(Some("passthrough"), None, 0, false),
            WsMode::Off
        );
        assert_eq!(
            routed.ingress_mode(Some("invalid"), Some(true), 2, false),
            WsMode::Pool
        );
        assert_eq!(
            routed.ingress_mode(Some(" Shared "), Some(false), 2, false),
            WsMode::Pool
        );
        assert_eq!(
            routed.ingress_mode(Some("ctx_pool"), Some(true), 0, false),
            WsMode::Off
        );
        assert_eq!(
            routed.ingress_mode(Some("http_bridge"), Some(true), 2, false),
            WsMode::HttpBridge
        );
        routed
            .configure(|key| (key == "GATEWAY_OPENAI_WS_APIKEY_ENABLED").then(|| "false".into()))
            .unwrap();
        assert_eq!(
            routed.ingress_mode(Some("ctx_pool"), None, 2, true),
            WsMode::Pool
        );
        assert_eq!(
            routed.ingress_mode(Some("ctx_pool"), None, 2, false),
            WsMode::Off
        );
        routed
            .configure(|key| (key == "GATEWAY_OPENAI_WS_OAUTH_ENABLED").then(|| "false".into()))
            .unwrap();
        assert_eq!(
            routed.ingress_mode(Some("ctx_pool"), None, 2, true),
            WsMode::Off
        );
        routed.apikey_enabled = true;
        routed.force_http = true;
        assert_eq!(
            routed.ingress_mode(Some("ctx_pool"), Some(true), 2, false),
            WsMode::Off
        );
    }
}
